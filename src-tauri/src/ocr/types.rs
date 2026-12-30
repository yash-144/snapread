use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PostProcessMode {
    #[default]
    Auto,
    Raw,
    SingleLine,
    Unwrap,
    PreserveLayout,
    MarkdownTable,
    MarkdownCode,
}

impl PostProcessMode {
    pub fn parse_cli(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().replace('-', "_").as_str() {
            "auto" => Some(Self::Auto),
            "raw" => Some(Self::Raw),
            "single_line" | "singleline" => Some(Self::SingleLine),
            "unwrap" => Some(Self::Unwrap),
            "preserve_layout" | "layout" => Some(Self::PreserveLayout),
            "markdown_table" | "table" | "md_table" => Some(Self::MarkdownTable),
            "markdown_code" | "code" | "md_code" => Some(Self::MarkdownCode),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct OcrWord {
    pub block_num: u32,
    pub par_num: u32,
    pub line_num: u32,
    pub word_num: u32,
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
    pub conf: f32,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OcrLine {
    pub block_num: u32,
    pub par_num: u32,
    pub line_num: u32,
    pub top: i32,
    pub height: i32,
    pub words: Vec<OcrWord>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RawOcrOutput {
    pub engine: String,
    pub languages: String,
    pub raw_text: String,
    pub lines: Vec<OcrLine>,
    pub words: usize,
    pub mean_confidence: Option<f32>,
    pub was_inverted: bool,
    pub psm_used: u8,
    pub dims: [u32; 2],
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OcrResult {
    pub id: String,
    pub text: String,
    pub raw_text: String,
    pub mode: PostProcessMode,
    pub engine: String,
    pub languages: String,
    pub dims: [u32; 2],
    pub words: usize,
    pub mean_confidence: Option<f32>,
    pub was_inverted: bool,
    pub psm_used: u8,
    pub duration_ms: u64,
    pub clipboard_copied: bool,
    pub warnings: Vec<String>,
    pub timestamp_ms: u64,
    pub thumbnail_data_url: Option<String>,
}
