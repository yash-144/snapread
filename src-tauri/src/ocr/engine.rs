use crate::error::SnapResult;
use crate::ocr::preprocess::PreprocessedImage;
use crate::ocr::types::RawOcrOutput;
use crate::state::CancelToken;
use std::path::PathBuf;

pub struct OcrRequest<'a> {
    pub image: &'a PreprocessedImage,
    pub lang: &'a str,
    pub psm_override: Option<u8>,
    pub cancel: &'a CancelToken,
}

pub trait OcrEngine: Send + Sync {
    fn name(&self) -> &'static str;
    fn binary_path(&self) -> Option<PathBuf>;
    fn version(&self) -> Option<String>;
    fn list_languages(&self) -> SnapResult<Vec<String>>;
    fn recognize(&self, request: OcrRequest<'_>) -> SnapResult<RawOcrOutput>;
}
