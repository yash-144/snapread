use crate::error::{SnapReadError, SnapResult};
use image::codecs::png::PngEncoder;
use image::imageops::FilterType;
use image::{ColorType, DynamicImage, GrayImage, ImageEncoder, ImageReader, RgbImage};
use std::io::Cursor;
use std::path::Path;

pub const MAX_INPUT_PIXELS: u64 = 40_000_000;
pub const MAX_WORKING_PIXELS: u64 = 16_000_000;
pub const QUIET_ZONE_PX: u32 = 14;
const TARGET_LINE_HEIGHT_PX: f32 = 32.0;

#[derive(Debug, Clone)]
pub struct PreprocessedImage {
    pub orig_dims: [u32; 2],
    pub padded_dims: [u32; 2],
    pub scale: f32,
    pub pad_px: u32,
    pub dpi: u32,
    pub was_inverted: bool,
    pub used_chromatic_fallback: bool,
    pub is_blank: bool,
    pub estimated_line_height_px: Option<f32>,
    pub luma: GrayImage,
}

impl PreprocessedImage {
    /// Encodes the preprocessed padded grayscale image as uncompressed binary PGM (`P5`).
    pub fn encode_pgm_p5(&self) -> Vec<u8> {
        encode_pgm_bytes(
            self.luma.width(),
            self.luma.height(),
            self.luma.as_raw(),
            false,
        )
    }

    /// Encodes the polarity-flipped version as binary PGM (`P5`) for low-confidence retries.
    pub fn encode_pgm_p5_inverted(&self) -> Vec<u8> {
        encode_pgm_bytes(
            self.luma.width(),
            self.luma.height(),
            self.luma.as_raw(),
            true,
        )
    }

    /// Maps a bounding box from padded/scaled Tesseract space back to original image pixels.
    pub fn unpad_bbox(&self, left: i32, top: i32, width: i32, height: i32) -> (i32, i32, i32, i32) {
        let pad = self.pad_px as f32;
        let inv_scale = if self.scale > 0.0 {
            1.0 / self.scale
        } else {
            1.0
        };
        let x = ((left as f32 - pad) * inv_scale).round().max(0.0) as i32;
        let y = ((top as f32 - pad) * inv_scale).round().max(0.0) as i32;
        let w = (width.max(0) as f32 * inv_scale).round().max(0.0) as i32;
        let h = (height.max(0) as f32 * inv_scale).round().max(0.0) as i32;
        let max_w = self.orig_dims[0] as i32;
        let max_h = self.orig_dims[1] as i32;
        (
            x.min(max_w),
            y.min(max_h),
            w.min((max_w - x).max(0)),
            h.min((max_h - y).max(0)),
        )
    }
}

pub fn encode_pgm_bytes(width: u32, height: u32, pixels: &[u8], invert: bool) -> Vec<u8> {
    let header = format!("P5\n{width} {height}\n255\n");
    let mut out = Vec::with_capacity(header.len() + pixels.len());
    out.extend_from_slice(header.as_bytes());
    if invert {
        out.extend(pixels.iter().map(|&p| 255u8.saturating_sub(p)));
    } else {
        out.extend_from_slice(pixels);
    }
    out
}

pub fn validate_dimensions(width: u32, height: u32) -> SnapResult<()> {
    if width == 0 || height == 0 {
        return Err(SnapReadError::invalid_image(
            "Captured image has zero dimensions.",
        ));
    }
    let total = u64::from(width) * u64::from(height);
    if total > MAX_INPUT_PIXELS {
        return Err(SnapReadError::invalid_image(format!(
            "Image is too large ({width}x{height}, {total} pixels; max {MAX_INPUT_PIXELS})."
        )));
    }
    Ok(())
}

/// Loads an image file after verifying its header dimensions to guard against decompression bombs.
pub fn load_image_safe(path: &Path) -> SnapResult<DynamicImage> {
    let reader = ImageReader::open(path)
        .map_err(|err| {
            SnapReadError::invalid_image("Unable to open captured image.")
                .with_detail(err.to_string())
        })?
        .with_guessed_format()
        .map_err(|err| {
            SnapReadError::invalid_image("Unable to detect image format.")
                .with_detail(err.to_string())
        })?;

    let (w, h) = reader.into_dimensions().map_err(|err| {
        SnapReadError::invalid_image("Unable to read image dimensions.")
            .with_detail(err.to_string())
    })?;
    validate_dimensions(w, h)?;

    let decoded = ImageReader::open(path)
        .map_err(|err| {
            SnapReadError::invalid_image("Unable to reopen captured image.")
                .with_detail(err.to_string())
        })?
        .with_guessed_format()
        .map_err(|err| {
            SnapReadError::invalid_image("Unable to detect image format.")
                .with_detail(err.to_string())
        })?
        .decode()
        .map_err(|err| {
            SnapReadError::invalid_image("Unable to decode captured image.")
                .with_detail(err.to_string())
        })?;
    validate_dimensions(decoded.width(), decoded.height())?;
    Ok(decoded)
}

pub fn preprocess_file(path: &Path) -> SnapResult<(PreprocessedImage, DynamicImage)> {
    let image = load_image_safe(path)?;
    let preprocessed = preprocess_dynamic_image(&image)?;
    Ok((preprocessed, image))
}

pub fn preprocess_dynamic_image(image: &DynamicImage) -> SnapResult<PreprocessedImage> {
    let orig_w = image.width();
    let orig_h = image.height();
    validate_dimensions(orig_w, orig_h)?;

    let rgb = flatten_alpha_over_background(image);
    let (mut luma, was_inverted, used_chromatic_fallback, is_blank) =
        normalize_polarity_and_contrast(&rgb);

    if is_blank {
        return Ok(PreprocessedImage {
            orig_dims: [orig_w, orig_h],
            padded_dims: [orig_w, orig_h],
            scale: 1.0,
            pad_px: 0,
            dpi: 144,
            was_inverted: false,
            used_chromatic_fallback: false,
            is_blank: true,
            estimated_line_height_px: None,
            luma,
        });
    }

    let measured_line_h = estimate_line_height(&luma);
    let mut scale = choose_scale_factor(orig_w, orig_h, measured_line_h);

    // Clamp working resolution before allocating scaled buffer.
    let est_pixels = (orig_w as f64 * scale as f64) * (orig_h as f64 * scale as f64);
    if est_pixels > MAX_WORKING_PIXELS as f64 {
        let cap_scale = (MAX_WORKING_PIXELS as f64 / (u64::from(orig_w) * u64::from(orig_h)) as f64)
            .sqrt() as f32;
        scale = cap_scale.min(scale).max(0.1);
    }

    let target_w = ((orig_w as f32 * scale).round() as u32).max(1);
    let target_h = ((orig_h as f32 * scale).round() as u32).max(1);
    let actual_scale = target_w as f32 / orig_w as f32;

    if target_w != orig_w || target_h != orig_h {
        let filter = if actual_scale > 1.0 {
            FilterType::Triangle
        } else {
            FilterType::CatmullRom
        };
        luma = image::imageops::resize(&luma, target_w, target_h, filter);
    }

    let padded = add_quiet_zone(&luma, QUIET_ZONE_PX, 255);
    let dpi = match measured_line_h {
        Some(h) => ((h * actual_scale) / 14.0 * 72.0)
            .round()
            .clamp(72.0, 400.0) as u32,
        None => (144.0 * actual_scale).round().clamp(96.0, 300.0) as u32,
    };

    Ok(PreprocessedImage {
        orig_dims: [orig_w, orig_h],
        padded_dims: [padded.width(), padded.height()],
        scale: actual_scale,
        pad_px: QUIET_ZONE_PX,
        dpi,
        was_inverted,
        used_chromatic_fallback,
        is_blank: false,
        estimated_line_height_px: measured_line_h,
        luma: padded,
    })
}

/// Flattens alpha-channel pixels over the median opaque background color (white if none).
pub fn flatten_alpha_over_background(image: &DynamicImage) -> RgbImage {
    if !image.color().has_alpha() {
        return image.to_rgb8();
    }

    let rgba = image.to_rgba8();
    let (w, h) = rgba.dimensions();
    let bg = estimate_opaque_bg_rgb(&rgba);
    let mut out = RgbImage::new(w, h);

    for (x, y, px) in rgba.enumerate_pixels() {
        let a = u16::from(px[3]);
        let inv = 255 - a;
        let r = ((u16::from(px[0]) * a + u16::from(bg[0]) * inv + 127) / 255) as u8;
        let g = ((u16::from(px[1]) * a + u16::from(bg[1]) * inv + 127) / 255) as u8;
        let b = ((u16::from(px[2]) * a + u16::from(bg[2]) * inv + 127) / 255) as u8;
        out.put_pixel(x, y, image::Rgb([r, g, b]));
    }
    out
}

fn estimate_opaque_bg_rgb(rgba: &image::RgbaImage) -> [u8; 3] {
    let (w, h) = rgba.dimensions();
    let mut rs = Vec::new();
    let mut gs = Vec::new();
    let mut bs = Vec::new();

    // Sample border first so transparent text stickers inherit their surrounding surface color.
    let step_x = (w / 64).max(1);
    let step_y = (h / 64).max(1);
    for x in (0..w).step_by(step_x as usize) {
        for y in [0, h.saturating_sub(1)] {
            let p = rgba.get_pixel(x, y);
            if p[3] >= 200 {
                rs.push(p[0]);
                gs.push(p[1]);
                bs.push(p[2]);
            }
        }
    }
    for y in (0..h).step_by(step_y as usize) {
        for x in [0, w.saturating_sub(1)] {
            let p = rgba.get_pixel(x, y);
            if p[3] >= 200 {
                rs.push(p[0]);
                gs.push(p[1]);
                bs.push(p[2]);
            }
        }
    }

    if rs.is_empty() {
        return [255, 255, 255];
    }

    rs.sort_unstable();
    gs.sort_unstable();
    bs.sort_unstable();
    let mid = rs.len() / 2;
    [rs[mid], gs[mid], bs[mid]]
}

fn estimate_bg_rgb(rgb: &RgbImage) -> [u8; 3] {
    let (w, h) = rgb.dimensions();
    let mut rs = Vec::new();
    let mut gs = Vec::new();
    let mut bs = Vec::new();
    let step_x = (w / 64).max(1) as usize;
    let step_y = (h / 64).max(1) as usize;

    for x in (0..w).step_by(step_x) {
        for y in [0, h.saturating_sub(1)] {
            let p = rgb.get_pixel(x, y);
            rs.push(p[0]);
            gs.push(p[1]);
            bs.push(p[2]);
        }
    }
    for y in (0..h).step_by(step_y) {
        for x in [0, w.saturating_sub(1)] {
            let p = rgb.get_pixel(x, y);
            rs.push(p[0]);
            gs.push(p[1]);
            bs.push(p[2]);
        }
    }
    if rs.is_empty() {
        return [255, 255, 255];
    }
    rs.sort_unstable();
    gs.sort_unstable();
    bs.sort_unstable();
    let mid = rs.len() / 2;
    [rs[mid], gs[mid], bs[mid]]
}

fn normalize_polarity_and_contrast(rgb: &RgbImage) -> (GrayImage, bool, bool, bool) {
    let (w, h) = rgb.dimensions();
    let total = (w as usize).saturating_mul(h as usize);
    let mut luma_hist = [0u64; 256];
    let mut luma_buf = Vec::with_capacity(total);

    for px in rgb.pixels() {
        let y = (0.2126 * f32::from(px[0]) + 0.7152 * f32::from(px[1]) + 0.0722 * f32::from(px[2]))
            .round()
            .clamp(0.0, 255.0) as u8;
        luma_hist[y as usize] += 1;
        luma_buf.push(y);
    }

    let p05 = percentile_from_hist(&luma_hist, total, 0.05);
    let p95 = percentile_from_hist(&luma_hist, total, 0.95);
    let luma_spread = p95.saturating_sub(p05);

    // Chromatic RGB-distance fallback when foreground & background share similar luminance.
    let bg_rgb = estimate_bg_rgb(rgb);
    let mut used_chromatic = false;
    let mut was_inverted = false;

    let mut out_raw = if luma_spread < 70 {
        let mut dist_hist = [0u64; 256];
        let mut dist_buf = Vec::with_capacity(total);
        for px in rgb.pixels() {
            let dr = f32::from(px[0]) - f32::from(bg_rgb[0]);
            let dg = f32::from(px[1]) - f32::from(bg_rgb[1]);
            let db = f32::from(px[2]) - f32::from(bg_rgb[2]);
            // Scale Euclidean RGB distance (max ~441.6) to 0..255.
            let dist = ((dr * dr + dg * dg + db * db).sqrt() * (255.0 / 441.67))
                .round()
                .clamp(0.0, 255.0) as u8;
            dist_hist[dist as usize] += 1;
            dist_buf.push(dist);
        }
        let dist_p98 = percentile_from_hist(&dist_hist, total, 0.98);
        if dist_p98 >= 28 && dist_p98 > luma_spread.saturating_add(12) {
            used_chromatic = true;
            // Background distance is near 0 -> map to white (255), ink -> dark (0).
            for v in &mut dist_buf {
                *v = 255u8.saturating_sub(*v);
            }
            dist_buf
        } else {
            luma_buf
        }
    } else {
        luma_buf
    };

    if !used_chromatic {
        let bg_luma = (0.2126 * f32::from(bg_rgb[0])
            + 0.7152 * f32::from(bg_rgb[1])
            + 0.0722 * f32::from(bg_rgb[2]))
        .round() as u8;
        let median_luma = percentile_from_hist(&luma_hist, total, 0.50);
        // Prefer border median, falling back to overall median when tightly cropped.
        let is_dark_bg = bg_luma < 128 || (bg_luma == 128 && median_luma < 128);
        if is_dark_bg && median_luma < 140 {
            for v in &mut out_raw {
                *v = 255u8.saturating_sub(*v);
            }
            was_inverted = true;
        }
    }

    // Recompute percentiles after any inversion or chromatic conversion.
    let mut final_hist = [0u64; 256];
    for &v in &out_raw {
        final_hist[v as usize] += 1;
    }
    let fp02 = percentile_from_hist(&final_hist, total, 0.02);
    let fp98 = percentile_from_hist(&final_hist, total, 0.98);
    let dynamic_range = fp98.saturating_sub(fp02);

    if dynamic_range < 8 {
        return (
            GrayImage::from_raw(w, h, out_raw).expect("luma buffer matches dimensions"),
            false,
            false,
            true,
        );
    }

    // Gentle p02..p98 contrast stretch when image doesn't already span near full range.
    if fp02 > 10 || fp98 < 245 {
        let lo = f32::from(fp02);
        let span = f32::from(dynamic_range.max(1));
        for v in &mut out_raw {
            let stretched = ((f32::from(*v) - lo) / span * 255.0)
                .round()
                .clamp(0.0, 255.0) as u8;
            *v = stretched;
        }
    }

    (
        GrayImage::from_raw(w, h, out_raw).expect("luma buffer matches dimensions"),
        was_inverted,
        used_chromatic,
        false,
    )
}

fn percentile_from_hist(hist: &[u64; 256], total: usize, quantile: f64) -> u8 {
    if total == 0 {
        return 0;
    }
    let target = ((total as f64) * quantile).ceil().max(1.0) as u64;
    let mut acc = 0u64;
    for (idx, &count) in hist.iter().enumerate() {
        acc += count;
        if acc >= target {
            return idx as u8;
        }
    }
    255
}

/// Estimates dominant glyph/line height via horizontal ink projection runs.
pub fn estimate_line_height(luma: &GrayImage) -> Option<f32> {
    let (w, h) = luma.dimensions();
    if w < 4 || h < 6 {
        return None;
    }

    let min_ink_per_row = (w / 100).max(2);
    let mut row_has_ink = vec![false; h as usize];
    for y in 0..h {
        let mut ink = 0u32;
        for x in 0..w {
            if luma.get_pixel(x, y)[0] < 180 {
                ink += 1;
                if ink >= min_ink_per_row {
                    row_has_ink[y as usize] = true;
                    break;
                }
            }
        }
    }

    let mut runs = Vec::new();
    let mut cur = 0u32;
    for has_ink in row_has_ink {
        if has_ink {
            cur += 1;
        } else if cur > 0 {
            if (4..=140).contains(&cur) {
                runs.push(cur);
            }
            cur = 0;
        }
    }
    if (4..=140).contains(&cur) {
        runs.push(cur);
    }

    if runs.is_empty() {
        return None;
    }
    runs.sort_unstable();
    Some(runs[runs.len() / 2] as f32)
}

/// Chooses a DPI/glyph-height-aware scale factor.
/// Avoids blindly 2x upscaling Retina 2x captures whose glyphs are already ~24–48px tall.
pub fn choose_scale_factor(width: u32, height: u32, measured_line_h: Option<f32>) -> f32 {
    if let Some(line_h) = measured_line_h {
        if line_h < 22.0 {
            return (TARGET_LINE_HEIGHT_PX / line_h).clamp(1.0, 3.0);
        }
        if line_h <= 48.0 {
            return 1.0;
        }
        return (TARGET_LINE_HEIGHT_PX / line_h).clamp(0.5, 1.0);
    }

    // Fallback when projection profile can't isolate lines (e.g. dense UI or single token).
    if height < 80 || (width < 400 && height < 200) {
        2.0
    } else {
        1.0
    }
}

fn add_quiet_zone(src: &GrayImage, pad: u32, fill: u8) -> GrayImage {
    let (w, h) = src.dimensions();
    let mut out = GrayImage::from_pixel(w + pad * 2, h + pad * 2, image::Luma([fill]));
    image::imageops::replace(&mut out, src, i64::from(pad), i64::from(pad));
    out
}

/// Generates a compact PNG data URL thumbnail in memory (<= `max_width` px wide).
pub fn make_thumbnail_data_url(image: &DynamicImage, max_width: u32) -> Option<String> {
    let (w, h) = (image.width(), image.height());
    if w == 0 || h == 0 || max_width == 0 {
        return None;
    }
    let thumb = if w > max_width {
        let ratio = f32::from(max_width as u16) / w as f32;
        let new_h = ((h as f32 * ratio).round() as u32).max(1);
        image.resize_exact(max_width, new_h, FilterType::Triangle)
    } else {
        image.clone()
    };

    let rgba = thumb.to_rgba8();
    let mut png_bytes = Vec::new();
    let encoder = PngEncoder::new(Cursor::new(&mut png_bytes));
    encoder
        .write_image(
            rgba.as_raw(),
            rgba.width(),
            rgba.height(),
            ColorType::Rgba8.into(),
        )
        .ok()?;
    Some(format!(
        "data:image/png;base64,{}",
        encode_base64(&png_bytes)
    ))
}

fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = if chunk.len() > 1 {
            u32::from(chunk[1])
        } else {
            0
        };
        let b2 = if chunk.len() > 2 {
            u32::from(chunk[2])
        } else {
            0
        };
        let n = (b0 << 16) | (b1 << 8) | b2;

        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, Rgba, RgbaImage};

    #[test]
    fn rejects_zero_and_decompression_bomb_dimensions() {
        assert!(validate_dimensions(0, 100).is_err());
        assert!(validate_dimensions(100, 0).is_err());
        assert!(validate_dimensions(10_000, 5_000).is_err()); // 50 MP > 40 MP
        assert!(validate_dimensions(5_120, 2_880).is_ok()); // 5K ~ 14.7 MP
    }

    #[test]
    fn flattens_transparent_alpha_over_white_instead_of_black() {
        let mut rgba = RgbaImage::from_pixel(40, 20, Rgba([0, 0, 0, 0]));
        // Draw dark text pixel at center
        rgba.put_pixel(20, 10, Rgba([0, 0, 0, 255]));
        let rgb = flatten_alpha_over_background(&DynamicImage::ImageRgba8(rgba));
        assert_eq!(rgb.get_pixel(0, 0), &Rgb([255, 255, 255]));
        assert_eq!(rgb.get_pixel(20, 10), &Rgb([0, 0, 0]));
    }

    #[test]
    fn inverts_dark_mode_images_automatically() {
        let mut rgb = RgbImage::from_pixel(120, 60, Rgb([24, 24, 28]));
        // White glyph band (16px tall)
        for y in 22..38 {
            for x in 20..100 {
                rgb.put_pixel(x, y, Rgb([235, 235, 240]));
            }
        }
        let prep = preprocess_dynamic_image(&DynamicImage::ImageRgb8(rgb)).expect("preprocess");
        assert!(prep.was_inverted, "dark background should be inverted");
        assert!(!prep.is_blank);
        // Border quiet zone is white (255)
        assert_eq!(prep.luma.get_pixel(0, 0)[0], 255);
    }

    #[test]
    fn chromatic_fallback_recovers_isoluminant_colored_text() {
        // Dark red background luma ~54, dark green text luma ~54 (low luma delta, high RGB delta)
        let mut rgb = RgbImage::from_pixel(120, 60, Rgb([180, 22, 22]));
        for y in 22..38 {
            for x in 20..100 {
                rgb.put_pixel(x, y, Rgb([12, 72, 12]));
            }
        }
        let prep = preprocess_dynamic_image(&DynamicImage::ImageRgb8(rgb)).expect("preprocess");
        assert!(
            prep.used_chromatic_fallback,
            "isoluminant chromatic text must trigger RGB-distance fallback"
        );
        assert!(!prep.is_blank);
    }

    #[test]
    fn short_circuits_blank_images() {
        let rgb = RgbImage::from_pixel(100, 50, Rgb([240, 240, 240]));
        let prep = preprocess_dynamic_image(&DynamicImage::ImageRgb8(rgb)).expect("preprocess");
        assert!(prep.is_blank);
    }

    #[test]
    fn does_not_upscale_retina_glyphs_but_upscales_tiny_1x() {
        assert!((choose_scale_factor(1200, 400, Some(30.0)) - 1.0).abs() < 0.001);
        assert!(choose_scale_factor(400, 100, Some(12.0)) > 2.0);
        assert!(choose_scale_factor(1200, 600, Some(72.0)) < 1.0);
        // Fallback when line height can't be measured:
        assert_eq!(choose_scale_factor(2400, 1400, None), 1.0);
        assert_eq!(choose_scale_factor(300, 50, None), 2.0);
    }

    #[test]
    fn encodes_valid_pgm_p5_and_unpads_bboxes() {
        let mut luma = GrayImage::from_pixel(2, 2, image::Luma([10]));
        luma.put_pixel(1, 0, image::Luma([200]));
        let prep = PreprocessedImage {
            orig_dims: [100, 50],
            padded_dims: [228, 128],
            scale: 2.0,
            pad_px: 14,
            dpi: 164,
            was_inverted: false,
            used_chromatic_fallback: false,
            is_blank: false,
            estimated_line_height_px: Some(16.0),
            luma,
        };
        let pgm = prep.encode_pgm_p5();
        assert_eq!(&pgm[..13], b"P5\n2 2\n255\n\x0a\xc8");
        assert_eq!(prep.unpad_bbox(34, 24, 40, 20), (10, 5, 20, 10));
    }

    #[test]
    fn generates_png_thumbnail_data_url() {
        let img = DynamicImage::ImageRgb8(RgbImage::from_pixel(320, 160, Rgb([10, 20, 30])));
        let url = make_thumbnail_data_url(&img, 160).expect("thumbnail");
        assert!(url.starts_with("data:image/png;base64,iVBORw0KGgo"));
    }
}
