use crate::ocr::types::{OcrLine, OcrWord, PostProcessMode, RawOcrOutput};

/// Applies the requested post-processing mode to a raw OCR output.
/// Preserves indentation in `Raw`, `PreserveLayout`, and `MarkdownCode`.
pub fn format_ocr(raw: &RawOcrOutput, mode: PostProcessMode) -> String {
    let effective = match mode {
        PostProcessMode::Auto => detect_auto_mode(raw),
        other => other,
    };

    match effective {
        PostProcessMode::Raw => format_raw(raw),
        PostProcessMode::SingleLine => format_single_line(raw),
        PostProcessMode::Unwrap => format_unwrap(raw),
        PostProcessMode::PreserveLayout => format_preserve_layout(raw),
        PostProcessMode::MarkdownTable => format_markdown_table(raw),
        PostProcessMode::MarkdownCode => format_markdown_code(raw),
        PostProcessMode::Auto => unreachable!(),
    }
}

/// Heuristic auto-detector favoring code indentation, aligned tables, or prose unwrapping.
pub fn detect_auto_mode(raw: &RawOcrOutput) -> PostProcessMode {
    if !raw.lines.is_empty() && looks_like_table(&raw.lines) {
        return PostProcessMode::MarkdownTable;
    }

    let raw_str = format_raw(raw);
    if looks_like_code(&raw_str) {
        return PostProcessMode::PreserveLayout;
    }

    let line_count = raw_str.lines().filter(|l| !l.trim().is_empty()).count();
    if line_count <= 1 {
        return PostProcessMode::SingleLine;
    }

    // Default to preserving layout if leading indentation varies meaningfully.
    let indented_lines = raw_str
        .lines()
        .filter(|l| !l.trim().is_empty() && (l.starts_with("  ") || l.starts_with('\t')))
        .count();
    if indented_lines >= 2 {
        return PostProcessMode::PreserveLayout;
    }

    PostProcessMode::Raw
}

fn format_raw(raw: &RawOcrOutput) -> String {
    let text = raw.raw_text.replace("\r\n", "\n");
    // Strip only trailing blank lines while strictly preserving leading indentation on every line!
    let mut lines: Vec<&str> = text.split('\n').collect();
    while let Some(last) = lines.last() {
        if last.trim().is_empty() {
            lines.pop();
        } else {
            break;
        }
    }
    while let Some(first) = lines.first() {
        if first.trim().is_empty() {
            lines.remove(0);
        } else {
            break;
        }
    }
    lines.join("\n")
}

fn format_single_line(raw: &RawOcrOutput) -> String {
    raw.raw_text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn format_unwrap(raw: &RawOcrOutput) -> String {
    let normalized = raw.raw_text.replace("\r\n", "\n");
    let mut paragraphs = Vec::new();
    let mut current: Vec<String> = Vec::new();

    for line in normalized.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if !current.is_empty() {
                paragraphs.push(join_wrapped_lines(&current));
                current.clear();
            }
        } else {
            current.push(trimmed.to_string());
        }
    }
    if !current.is_empty() {
        paragraphs.push(join_wrapped_lines(&current));
    }
    paragraphs.join("\n\n")
}

fn join_wrapped_lines(lines: &[String]) -> String {
    let mut out = String::new();
    for line in lines {
        if out.is_empty() {
            out.push_str(line);
        } else if out.ends_with('-')
            && line
                .chars()
                .next()
                .map(|c| c.is_ascii_lowercase())
                .unwrap_or(false)
        {
            out.pop();
            out.push_str(line);
        } else {
            out.push(' ');
            out.push_str(line);
        }
    }
    out
}

fn format_preserve_layout(raw: &RawOcrOutput) -> String {
    if raw.lines.is_empty() {
        return format_raw(raw);
    }

    let char_w = estimate_char_width(&raw.lines);
    let min_left = raw
        .lines
        .iter()
        .flat_map(|l| l.words.iter().map(|w| w.left))
        .min()
        .unwrap_or(0);

    let mut out_lines = Vec::with_capacity(raw.lines.len());
    let mut prev_bottom: Option<i32> = None;

    for line in &raw.lines {
        if line.words.is_empty() {
            continue;
        }
        if let Some(pb) = prev_bottom {
            let line_h = line.height.max(10) as f32;
            if (line.top - pb) as f32 > line_h * 0.9 {
                out_lines.push(String::new());
            }
        }

        let mut buf = String::new();
        let mut cursor_col = 0usize;

        for word in &line.words {
            if buf.is_empty() {
                let indent_cols = ((word.left - min_left).max(0) as f32 / char_w).round() as usize;
                for _ in 0..indent_cols {
                    buf.push(' ');
                }
                cursor_col = indent_cols;
            } else {
                let prev = line
                    .words
                    .iter()
                    .take_while(|w| !std::ptr::eq(*w, word))
                    .last();
                let px_gap = prev
                    .map(|p| (word.left - (p.left + p.width)).max(0) as f32)
                    .unwrap_or(0.0);
                // Normal word spacing in proportional/Retina fonts often exceeds 1.0 * char_w;
                // emit a single space unless the horizontal gap clearly indicates column alignment.
                let gap = if px_gap < char_w * 1.85 {
                    1
                } else {
                    let target_col =
                        ((word.left - min_left).max(0) as f32 / char_w).round() as usize;
                    target_col.saturating_sub(cursor_col).clamp(2, 16)
                };
                for _ in 0..gap {
                    buf.push(' ');
                }
                cursor_col += gap;
            }
            buf.push_str(&word.text);
            cursor_col += word.text.chars().count();
        }
        out_lines.push(buf);
        prev_bottom = Some(line.top + line.height);
    }

    out_lines.join("\n")
}

fn format_markdown_code(raw: &RawOcrOutput) -> String {
    let body = if raw.lines.is_empty() {
        format_raw(raw)
    } else {
        // Use preserved layout so code indentation survives, but keep raw if raw already had leading spaces.
        let layout = format_preserve_layout(raw);
        if layout.trim().is_empty() {
            format_raw(raw)
        } else {
            layout
        }
    };
    let lang_hint = guess_code_fence_lang(&body);
    let fence = if body.contains("```") { "````" } else { "```" };
    format!("{fence}{lang_hint}\n{body}\n{fence}")
}

fn format_markdown_table(raw: &RawOcrOutput) -> String {
    let rows = extract_table_rows(&raw.lines);
    if rows.is_empty() {
        // Fallback: split raw lines on 2+ spaces or tabs.
        let fallback_rows: Vec<Vec<String>> = format_raw(raw)
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(split_row_text)
            .collect();
        return render_markdown_table(&fallback_rows);
    }
    render_markdown_table(&rows)
}

fn render_markdown_table(rows: &[Vec<String>]) -> String {
    if rows.is_empty() {
        return String::new();
    }
    let cols = rows.iter().map(Vec::len).max().unwrap_or(0).max(1);
    let mut lines = Vec::with_capacity(rows.len() + 1);

    for (idx, row) in rows.iter().enumerate() {
        let mut cells = Vec::with_capacity(cols);
        for c in 0..cols {
            let cell = row
                .get(c)
                .map(|s| s.trim().replace('|', "\\|"))
                .unwrap_or_default();
            cells.push(cell);
        }
        lines.push(format!("| {} |", cells.join(" | ")));
        if idx == 0 {
            let sep = vec!["---"; cols].join(" | ");
            lines.push(format!("| {sep} |"));
        }
    }

    lines.join("\n")
}

fn split_row_text(line: &str) -> Vec<String> {
    if line.contains('\t') {
        return line.split('\t').map(|s| s.trim().to_string()).collect();
    }
    let mut cells = Vec::new();
    let mut current = String::new();
    let mut space_run = 0usize;
    for ch in line.trim().chars() {
        if ch == ' ' {
            space_run += 1;
            if space_run == 2 {
                let cell = current.trim_end().to_string();
                if !cell.is_empty() {
                    cells.push(cell);
                }
                current.clear();
            } else if space_run == 1 {
                current.push(ch);
            }
        } else {
            space_run = 0;
            current.push(ch);
        }
    }
    let tail = current.trim().to_string();
    if !tail.is_empty() {
        cells.push(tail);
    }
    cells
}

fn extract_table_rows(lines: &[OcrLine]) -> Vec<Vec<String>> {
    if lines.is_empty() {
        return Vec::new();
    }

    let char_w = estimate_char_width(lines);
    let gap_threshold = (char_w * 2.2).max(16.0);

    // First segment each line into visual cell spans based on horizontal gaps.
    let mut line_cells: Vec<Vec<(i32, String)>> = Vec::new();
    let mut anchors: Vec<i32> = Vec::new();

    for line in lines {
        if line.words.is_empty() {
            continue;
        }
        let mut cells: Vec<(i32, String)> = Vec::new();
        let mut cur_start = line.words[0].left;
        let mut cur_end = line.words[0].left + line.words[0].width;
        let mut cur_text = line.words[0].text.clone();

        for w in &line.words[1..] {
            let gap = (w.left - cur_end) as f32;
            if gap >= gap_threshold {
                cells.push((cur_start, cur_text));
                cur_start = w.left;
                cur_text = w.text.clone();
            } else {
                cur_text.push(' ');
                cur_text.push_str(&w.text);
            }
            cur_end = cur_end.max(w.left + w.width);
        }
        cells.push((cur_start, cur_text));
        for (start, _) in &cells {
            anchors.push(*start);
        }
        line_cells.push(cells);
    }

    // Cluster cell x-starts into shared column buckets.
    anchors.sort_unstable();
    let cluster_tol = (char_w * 4.0).max(28.0) as i32;
    let mut columns: Vec<(i32, usize)> = Vec::new(); // (mean_x, count)
    for x in anchors {
        if let Some(last) = columns.last_mut() {
            if (x - last.0).abs() <= cluster_tol {
                let total = last.0 as i64 * last.1 as i64 + x as i64;
                last.1 += 1;
                last.0 = (total / last.1 as i64) as i32;
                continue;
            }
        }
        columns.push((x, 1));
    }

    if columns.is_empty() {
        return Vec::new();
    }

    let col_centers: Vec<i32> = columns.into_iter().map(|(x, _)| x).collect();
    let mut rows = Vec::with_capacity(line_cells.len());

    for cells in line_cells {
        let mut row = vec![String::new(); col_centers.len()];
        for (start, text) in cells {
            let best_col = col_centers
                .iter()
                .enumerate()
                .min_by_key(|(_, cx)| (**cx - start).abs())
                .map(|(i, _)| i)
                .unwrap_or(0);
            if row[best_col].is_empty() {
                row[best_col] = text;
            } else {
                row[best_col].push(' ');
                row[best_col].push_str(&text);
            }
        }
        rows.push(row);
    }
    rows
}

fn estimate_char_width(lines: &[OcrLine]) -> f32 {
    let mut samples = Vec::new();
    for line in lines {
        for word in &line.words {
            let len = word.text.chars().count();
            if len > 0 && word.width > 0 {
                samples.push(word.width as f32 / len as f32);
            }
        }
    }
    if samples.is_empty() {
        return 8.0;
    }
    samples.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    samples[samples.len() / 2].clamp(4.0, 24.0)
}

fn looks_like_table(lines: &[OcrLine]) -> bool {
    if lines.len() < 2 {
        return false;
    }
    let rows = extract_table_rows(lines);
    let col_count = rows.first().map(Vec::len).unwrap_or(0);
    if col_count < 2 {
        return false;
    }
    let multi_cell_rows = rows
        .iter()
        .filter(|r| r.iter().filter(|c| !c.trim().is_empty()).count() >= 2)
        .count();
    multi_cell_rows >= 2 && multi_cell_rows * 2 >= rows.len()
}

fn looks_like_code(text: &str) -> bool {
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    if lines.is_empty() {
        return false;
    }
    let mut score = 0usize;
    let markers = [
        "{",
        "}",
        "=>",
        "->",
        "::",
        "fn ",
        "def ",
        "const ",
        "let ",
        "import ",
        "return ",
        "pub ",
        "SELECT ",
        "ERROR",
        "WARN",
        "Traceback",
        "```",
        "export ",
    ];
    for line in &lines {
        if line.starts_with("  ") || line.starts_with('\t') {
            score += 1;
        }
        if markers.iter().any(|m| line.contains(m)) {
            score += 1;
        }
        if line.trim_end().ends_with(';') {
            score += 1;
        }
    }
    score >= 2
}

fn guess_code_fence_lang(text: &str) -> &'static str {
    if text.contains("fn ")
        && (text.contains("->")
            || text.contains("let ")
            || text.contains("pub ")
            || text.contains("println!"))
    {
        "rust"
    } else if text.contains("def ") && text.contains(':') {
        "python"
    } else if text.contains("const ") || text.contains("function ") || text.contains("=>") {
        "js"
    } else if text.contains("SELECT ") && text.contains("FROM ") {
        "sql"
    } else if text.trim_start().starts_with('{') && text.contains("\":") {
        "json"
    } else if text.starts_with("$ ") || text.contains("#!/bin/") {
        "sh"
    } else {
        ""
    }
}

/// Rebuilds `raw_text` from structured `OcrLine`s while keeping inter-word spacing hints.
pub fn reconstruct_raw_text(lines: &[OcrLine]) -> String {
    if lines.is_empty() {
        return String::new();
    }
    let char_w = estimate_char_width(lines);
    let min_left = lines
        .iter()
        .flat_map(|l| l.words.iter().map(|w| w.left))
        .min()
        .unwrap_or(0);

    let mut out = Vec::with_capacity(lines.len());
    let mut prev_bottom: Option<i32> = None;

    for line in lines {
        if line.words.is_empty() {
            continue;
        }
        if let Some(pb) = prev_bottom {
            let line_h = line.height.max(10) as f32;
            if (line.top - pb) as f32 > line_h * 0.9 {
                out.push(String::new());
            }
        }
        let indent_cols = ((line.words[0].left - min_left).max(0) as f32 / char_w).round() as usize;
        let mut s = " ".repeat(indent_cols);
        for (i, w) in line.words.iter().enumerate() {
            if i > 0 {
                let gap =
                    (w.left - (line.words[i - 1].left + line.words[i - 1].width)).max(0) as f32;
                let spaces = if gap < char_w * 1.85 {
                    1
                } else {
                    (gap / char_w).round().clamp(2.0, 16.0) as usize
                };
                s.push_str(&" ".repeat(spaces));
            }
            s.push_str(&w.text);
        }
        out.push(s);
        prev_bottom = Some(line.top + line.height);
    }
    out.join("\n")
}

/// Helper for constructing `OcrLine`s from flat TSV words sorted by page/block/par/line/word.
pub fn group_words_into_lines(mut words: Vec<OcrWord>) -> Vec<OcrLine> {
    words.retain(|w| !w.text.is_empty());
    words.sort_by_key(|w| (w.block_num, w.par_num, w.line_num, w.left, w.word_num));

    let mut lines: Vec<OcrLine> = Vec::new();
    for word in words {
        if let Some(last) = lines.last_mut() {
            if last.block_num == word.block_num
                && last.par_num == word.par_num
                && last.line_num == word.line_num
            {
                last.top = last.top.min(word.top);
                last.height = last.height.max(word.height);
                last.words.push(word);
                continue;
            }
        }
        lines.push(OcrLine {
            block_num: word.block_num,
            par_num: word.par_num,
            line_num: word.line_num,
            top: word.top,
            height: word.height,
            words: vec![word],
        });
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(line: u32, left: i32, top: i32, width: i32, text: &str) -> OcrWord {
        OcrWord {
            block_num: 1,
            par_num: 1,
            line_num: line,
            word_num: 1,
            left,
            top,
            width,
            height: 16,
            conf: 95.0,
            text: text.to_string(),
        }
    }

    fn sample_code_output() -> RawOcrOutput {
        let lines = group_words_into_lines(vec![
            word(1, 0, 0, 16, "fn"),
            word(1, 24, 0, 48, "main()"),
            word(1, 80, 0, 8, "{"),
            word(2, 32, 24, 24, "let"),
            word(2, 64, 24, 8, "x"),
            word(2, 80, 24, 8, "="),
            word(2, 96, 24, 16, "42;"),
            word(3, 0, 48, 8, "}"),
        ]);
        RawOcrOutput {
            engine: "tesseract".to_string(),
            languages: "eng".to_string(),
            raw_text: "fn main() {\n    let x = 42;\n}".to_string(),
            lines,
            words: 8,
            mean_confidence: Some(95.0),
            was_inverted: false,
            psm_used: 6,
            dims: [200, 80],
            warnings: Vec::new(),
        }
    }

    fn sample_table_output() -> RawOcrOutput {
        let lines = group_words_into_lines(vec![
            word(1, 0, 0, 32, "Name"),
            word(1, 120, 0, 32, "Port"),
            word(1, 220, 0, 40, "State"),
            word(2, 0, 24, 24, "api"),
            word(2, 120, 24, 32, "8080"),
            word(2, 220, 24, 16, "up"),
            word(3, 0, 48, 16, "db"),
            word(3, 120, 48, 32, "5432"),
            word(3, 220, 48, 16, "up"),
        ]);
        RawOcrOutput {
            engine: "tesseract".to_string(),
            languages: "eng".to_string(),
            raw_text: reconstruct_raw_text(&lines),
            lines,
            words: 9,
            mean_confidence: Some(96.0),
            was_inverted: false,
            psm_used: 6,
            dims: [300, 80],
            warnings: Vec::new(),
        }
    }

    #[test]
    fn formats_all_seven_modes() {
        let code = sample_code_output();
        assert_eq!(
            format_ocr(&code, PostProcessMode::Raw),
            "fn main() {\n    let x = 42;\n}"
        );
        assert_eq!(
            format_ocr(&code, PostProcessMode::SingleLine),
            "fn main() { let x = 42; }"
        );
        assert_eq!(
            format_ocr(&code, PostProcessMode::PreserveLayout),
            "fn main() {\n    let x = 42;\n}"
        );
        assert_eq!(
            format_ocr(&code, PostProcessMode::MarkdownCode),
            "```rust\nfn main() {\n    let x = 42;\n}\n```"
        );
        assert_eq!(detect_auto_mode(&code), PostProcessMode::PreserveLayout);
        assert_eq!(
            format_ocr(&code, PostProcessMode::Auto),
            "fn main() {\n    let x = 42;\n}"
        );

        let prose = RawOcrOutput {
            raw_text: "The quick brown fox\njumps over a hyphen-\nated word.\n\nSecond paragraph."
                .to_string(),
            lines: Vec::new(),
            ..code.clone()
        };
        assert_eq!(
            format_ocr(&prose, PostProcessMode::Unwrap),
            "The quick brown fox jumps over a hyphenated word.\n\nSecond paragraph."
        );

        let table = sample_table_output();
        assert_eq!(detect_auto_mode(&table), PostProcessMode::MarkdownTable);
        let md = format_ocr(&table, PostProcessMode::MarkdownTable);
        assert_eq!(
            md,
            "| Name | Port | State |\n| --- | --- | --- |\n| api | 8080 | up |\n| db | 5432 | up |"
        );
    }

    #[test]
    fn preserves_leading_indentation_in_raw_mode() {
        let raw = RawOcrOutput {
            engine: "tesseract".to_string(),
            languages: "eng".to_string(),
            raw_text: "\n    indented_line\n        deeper\n\n".to_string(),
            lines: Vec::new(),
            words: 2,
            mean_confidence: Some(90.0),
            was_inverted: false,
            psm_used: 6,
            dims: [100, 40],
            warnings: Vec::new(),
        };
        assert_eq!(
            format_ocr(&raw, PostProcessMode::Raw),
            "    indented_line\n        deeper"
        );
    }
}
