use crate::error::{SnapReadError, SnapResult};
use std::path::{Path, PathBuf};
use tempfile::{Builder, TempDir};

/// RAII temporary directory scoped to a single capture invocation.
/// On Unix, created with mode `0700` and placed under `$XDG_RUNTIME_DIR` when available.
/// Automatically removed on drop (including early returns and panics).
pub struct CaptureTempDir {
    dir: TempDir,
}

impl CaptureTempDir {
    pub fn new() -> SnapResult<Self> {
        let base = preferred_temp_base();
        Self::new_in(base.as_deref())
    }

    pub fn new_in(base: Option<&Path>) -> SnapResult<Self> {
        let mut builder = Builder::new();
        builder.prefix("snapread-");

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let dir = match base {
                Some(parent) => builder.tempdir_in(parent),
                None => builder.tempdir(),
            }
            .map_err(|err| {
                SnapReadError::io("Unable to create temporary capture directory.", err)
            })?;
            std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).map_err(
                |err| {
                    SnapReadError::io(
                        "Unable to restrict permissions on temporary capture directory.",
                        err,
                    )
                },
            )?;
            Ok(Self { dir })
        }

        #[cfg(not(unix))]
        {
            let dir = match base {
                Some(parent) => builder.tempdir_in(parent),
                None => builder.tempdir(),
            }
            .map_err(|err| {
                SnapReadError::io("Unable to create temporary capture directory.", err)
            })?;
            Ok(Self { dir })
        }
    }

    pub fn path(&self) -> &Path {
        self.dir.path()
    }

    pub fn capture_png_path(&self) -> PathBuf {
        self.dir.path().join("capture.png")
    }
}

fn preferred_temp_base() -> Option<PathBuf> {
    #[cfg(unix)]
    {
        if let Ok(xdg) = std::env::var("XDG_RUNTIME_DIR") {
            let candidate = PathBuf::from(xdg);
            if candidate.is_absolute() && candidate.is_dir() {
                return Some(candidate);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn temp_dir_is_private_and_cleaned_on_drop() {
        let captured_path: PathBuf;
        {
            let temp = CaptureTempDir::new().expect("create temp dir");
            captured_path = temp.path().to_path_buf();
            assert!(captured_path.exists());
            assert!(
                !captured_path.to_string_lossy().ends_with("/tmp/snapread"),
                "must never use fixed /tmp/snapread path"
            );

            let png_path = temp.capture_png_path();
            std::fs::write(&png_path, b"secret-bytes").expect("write temp file");
            assert!(png_path.exists());

            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = std::fs::metadata(&captured_path)
                    .expect("stat temp dir")
                    .permissions()
                    .mode()
                    & 0o777;
                assert_eq!(mode, 0o700, "temp dir must have 0700 permissions on Unix");
            }
        }
        assert!(
            !captured_path.exists(),
            "temp dir and its contents must be removed on Drop"
        );
    }

    #[test]
    fn temp_dir_respects_custom_parent_dir() {
        let parent = Builder::new().prefix("snapread-parent-").tempdir().unwrap();
        let child_path: PathBuf;
        {
            let temp = CaptureTempDir::new_in(Some(parent.path())).expect("create in parent");
            child_path = temp.path().to_path_buf();
            assert!(child_path.starts_with(parent.path()));
        }
        assert!(!child_path.exists());
        assert!(parent.path().exists());
    }
}
