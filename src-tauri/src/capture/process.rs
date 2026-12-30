use crate::error::{SnapReadError, SnapResult};
use crate::state::CancelToken;
use std::io::{Read, Write};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

#[cfg(target_os = "windows")]
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub struct ProcessOutput {
    pub status: ExitStatus,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

/// Configures platform-specific child isolation (`CREATE_NO_WINDOW` on Windows,
/// own process group on Unix so timeout/cancel kills descendants too).
pub fn configure_subprocess(cmd: &mut Command) {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
}

/// Terminates a child process and, on Unix, its entire process group.
pub fn kill_process_tree(child: &mut Child) {
    #[cfg(unix)]
    {
        let pid = child.id() as i32;
        if pid > 0 {
            // SAFETY: Negative PID targets the dedicated process group created via process_group(0).
            unsafe {
                libc::kill(-pid, libc::SIGKILL);
            }
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Runs a subprocess with optional stdin payload, deadlock-free stdout/stderr readers,
/// timeout enforcement, and cooperative `CancelToken` abort.
pub fn run_with_timeout(
    cmd: &mut Command,
    stdin_bytes: Option<&[u8]>,
    timeout: Duration,
    cancel: &CancelToken,
    label: &str,
) -> SnapResult<ProcessOutput> {
    if cancel.is_cancelled() {
        return Err(SnapReadError::cancelled());
    }

    configure_subprocess(cmd);
    cmd.stdin(if stdin_bytes.is_some() {
        Stdio::piped()
    } else {
        Stdio::null()
    });
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());

    let mut child = cmd.spawn().map_err(|err| {
        SnapReadError::capture_failed(format!("Failed to launch {label}."))
            .with_detail(err.to_string())
    })?;

    let mut stdout_pipe = child
        .stdout
        .take()
        .ok_or_else(|| SnapReadError::internal(format!("Missing stdout pipe for {label}.")))?;
    let mut stderr_pipe = child
        .stderr
        .take()
        .ok_or_else(|| SnapReadError::internal(format!("Missing stderr pipe for {label}.")))?;

    let stdout_handle = thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout_pipe.read_to_end(&mut buf);
        buf
    });
    let stderr_handle = thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stderr_pipe.read_to_end(&mut buf);
        buf
    });

    let writer_handle = if let Some(payload) = stdin_bytes {
        let mut stdin_pipe = child
            .stdin
            .take()
            .ok_or_else(|| SnapReadError::internal(format!("Missing stdin pipe for {label}.")))?;
        let owned = payload.to_vec();
        Some(thread::spawn(move || {
            let _ = stdin_pipe.write_all(&owned);
            let _ = stdin_pipe.flush();
            // Explicitly dropped here to signal EOF to child.
        }))
    } else {
        None
    };

    let start = Instant::now();
    let status = loop {
        if cancel.is_cancelled() {
            kill_process_tree(&mut child);
            join_pipes(writer_handle, stdout_handle, stderr_handle);
            return Err(SnapReadError::cancelled());
        }
        if start.elapsed() >= timeout {
            kill_process_tree(&mut child);
            join_pipes(writer_handle, stdout_handle, stderr_handle);
            return Err(SnapReadError::timeout(format!(
                "{label} timed out after {}s.",
                timeout.as_secs()
            )));
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => thread::sleep(Duration::from_millis(25)),
            Err(err) => {
                kill_process_tree(&mut child);
                join_pipes(writer_handle, stdout_handle, stderr_handle);
                return Err(SnapReadError::internal(format!(
                    "Failed waiting for {label}: {err}"
                )));
            }
        }
    };

    if let Some(wh) = writer_handle {
        let _ = wh.join();
    }
    let stdout = stdout_handle.join().unwrap_or_default();
    let stderr = stderr_handle.join().unwrap_or_default();

    Ok(ProcessOutput {
        status,
        stdout,
        stderr,
    })
}

fn join_pipes(
    writer: Option<thread::JoinHandle<()>>,
    stdout: thread::JoinHandle<Vec<u8>>,
    stderr: thread::JoinHandle<Vec<u8>>,
) {
    if let Some(wh) = writer {
        let _ = wh.join();
    }
    let _ = stdout.join();
    let _ = stderr.join();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn cancels_and_times_out_cleanly() {
        let cancel = CancelToken::new();
        let mut cmd = Command::new("sleep");
        cmd.arg("5");
        let err = run_with_timeout(&mut cmd, None, Duration::from_millis(120), &cancel, "sleep")
            .err()
            .expect("should timeout");
        assert_eq!(err.kind, crate::error::ErrorKind::Timeout);

        cancel.cancel();
        let mut cmd2 = Command::new("echo");
        cmd2.arg("hi");
        let err2 = run_with_timeout(&mut cmd2, None, Duration::from_secs(2), &cancel, "echo")
            .err()
            .expect("should cancel");
        assert_eq!(err2.kind, crate::error::ErrorKind::Cancelled);
    }
}
