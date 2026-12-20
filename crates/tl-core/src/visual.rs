//! Pure-Rust PNG pixel comparison for visual diff assertions (E03-S06).
use std::io::Cursor;

use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum VisualDiffError {
    #[error(
        "invalid baseline name '{0}': use 1..=64 ASCII characters from [A-Za-z0-9._-] without '..'"
    )]
    InvalidBaselineName(String),
    #[error("failed to decode PNG: {0}")]
    Decode(String),
    #[error("failed to encode diff PNG: {0}")]
    Encode(String),
    #[error("image dimensions are invalid (0x0)")]
    EmptyImage,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VisualDiff {
    pub diff_percent: f64,
    pub diff_pixels: u64,
    pub total_pixels: u64,
    pub width: u32,
    pub height: u32,
    pub size_mismatch: bool,
    pub diff_png_bytes: Vec<u8>,
}

/// Validates a baseline name: 1..=64 ASCII chars from `[A-Za-z0-9._-]`, no `..`, `/`, or `\`.
pub fn validate_baseline_name(name: &str) -> Result<(), VisualDiffError> {
    if name.is_empty()
        || name.len() > 64
        || name.contains("..")
        || name.starts_with('.')
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    {
        return Err(VisualDiffError::InvalidBaselineName(name.to_owned()));
    }
    Ok(())
}

struct RgbaImage {
    width: u32,
    height: u32,
    data: Vec<u8>,
}

fn decode_rgba(bytes: &[u8]) -> Result<RgbaImage, VisualDiffError> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder
        .read_info()
        .map_err(|e| VisualDiffError::Decode(e.to_string()))?;
    let mut buf =
        vec![
            0u8;
            reader
                .output_buffer_size()
                .ok_or_else(|| VisualDiffError::Decode("image buffer size overflow".into()))?
        ];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|e| VisualDiffError::Decode(e.to_string()))?;
    if info.width == 0 || info.height == 0 {
        return Err(VisualDiffError::EmptyImage);
    }
    let raw = &buf[..info.buffer_size()];
    let pixel_count = (info.width as usize)
        .checked_mul(info.height as usize)
        .ok_or_else(|| VisualDiffError::Decode("dimension overflow".into()))?;
    let mut rgba = Vec::with_capacity(pixel_count * 4);
    match info.color_type {
        png::ColorType::Rgba => rgba.extend_from_slice(raw),
        png::ColorType::Rgb => {
            for px in raw.as_chunks::<3>().0 {
                rgba.extend_from_slice(&[px[0], px[1], px[2], 255]);
            }
        }
        png::ColorType::GrayscaleAlpha => {
            for px in raw.as_chunks::<2>().0 {
                rgba.extend_from_slice(&[px[0], px[0], px[0], px[1]]);
            }
        }
        png::ColorType::Grayscale => {
            for &g in raw {
                rgba.extend_from_slice(&[g, g, g, 255]);
            }
        }
        other => {
            return Err(VisualDiffError::Decode(format!(
                "unsupported color type {other:?}"
            )));
        }
    }
    Ok(RgbaImage {
        width: info.width,
        height: info.height,
        data: rgba,
    })
}

pub fn encode_rgba_png(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, VisualDiffError> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|e| VisualDiffError::Encode(e.to_string()))?;
        writer
            .write_image_data(rgba)
            .map_err(|e| VisualDiffError::Encode(e.to_string()))?;
    }
    Ok(out)
}

/// Compares two PNG images pixel-by-pixel over `max(w1, w2) x max(h1, h2)`.
/// Pixels differing by more than `per_channel_tolerance` on any RGBA channel are marked red
/// in `diff_png_bytes`.
pub fn compare_png(
    baseline_png: &[u8],
    actual_png: &[u8],
    per_channel_tolerance: u8,
) -> Result<VisualDiff, VisualDiffError> {
    let base = decode_rgba(baseline_png)?;
    let act = decode_rgba(actual_png)?;
    let width = base.width.max(act.width);
    let height = base.height.max(act.height);
    let size_mismatch = base.width != act.width || base.height != act.height;
    let total_pixels = u64::from(width) * u64::from(height);
    let mut diff_pixels = 0u64;
    let mut diff_rgba = vec![0u8; (total_pixels as usize) * 4];

    for y in 0..height {
        for x in 0..width {
            let dst = ((y as usize) * (width as usize) + (x as usize)) * 4;
            let in_base = x < base.width && y < base.height;
            let in_act = x < act.width && y < act.height;
            if in_base && in_act {
                let bi = ((y as usize) * (base.width as usize) + (x as usize)) * 4;
                let ai = ((y as usize) * (act.width as usize) + (x as usize)) * 4;
                let bp = &base.data[bi..bi + 4];
                let ap = &act.data[ai..ai + 4];
                let changed = bp
                    .iter()
                    .zip(ap.iter())
                    .any(|(&a, &b)| a.abs_diff(b) > per_channel_tolerance);
                if changed {
                    diff_pixels += 1;
                    diff_rgba[dst..dst + 4].copy_from_slice(&[220, 38, 38, 255]);
                } else {
                    let lum = ((u16::from(ap[0]) + u16::from(ap[1]) + u16::from(ap[2])) / 3) as u8;
                    let faded = lum / 2 + 128;
                    diff_rgba[dst..dst + 4].copy_from_slice(&[faded, faded, faded, 255]);
                }
            } else {
                diff_pixels += 1;
                diff_rgba[dst..dst + 4].copy_from_slice(&[220, 38, 38, 255]);
            }
        }
    }

    let diff_percent = if total_pixels == 0 {
        0.0
    } else {
        (diff_pixels as f64) * 100.0 / (total_pixels as f64)
    };
    let diff_png_bytes = encode_rgba_png(width, height, &diff_rgba)?;

    Ok(VisualDiff {
        diff_percent,
        diff_pixels,
        total_pixels,
        width,
        height,
        size_mismatch,
        diff_png_bytes,
    })
}

/// Checks whether bytes begin with a valid PNG signature and decodable header.
pub fn validate_png_bytes(bytes: &[u8]) -> Result<(), VisualDiffError> {
    let _ = decode_rgba(bytes)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid_png(w: u32, h: u32, rgba: [u8; 4]) -> Vec<u8> {
        let mut buf = Vec::with_capacity((w * h * 4) as usize);
        for _ in 0..(w * h) {
            buf.extend_from_slice(&rgba);
        }
        encode_rgba_png(w, h, &buf).unwrap()
    }

    #[test]
    fn identical_png_has_zero_diff() {
        let img = solid_png(4, 4, [10, 20, 30, 255]);
        let d = compare_png(&img, &img, 4).unwrap();
        assert_eq!(d.diff_pixels, 0);
        assert_eq!(d.diff_percent, 0.0);
        assert!(!d.size_mismatch);
        assert!(validate_png_bytes(&d.diff_png_bytes).is_ok());
    }

    #[test]
    fn modified_pixel_reports_exact_percent() {
        let base = solid_png(2, 2, [0, 0, 0, 255]);
        let mut act_px = vec![0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255, 255];
        let act = encode_rgba_png(2, 2, &act_px).unwrap();
        let d = compare_png(&base, &act, 4).unwrap();
        assert_eq!(d.diff_pixels, 1);
        assert_eq!(d.total_pixels, 4);
        assert!((d.diff_percent - 25.0).abs() < 1e-6);
        assert!(!d.size_mismatch);

        act_px[12] = 3;
        act_px[13] = 2;
        act_px[14] = 1;
        let tol_act = encode_rgba_png(2, 2, &act_px).unwrap();
        let d2 = compare_png(&base, &tol_act, 4).unwrap();
        assert_eq!(d2.diff_pixels, 0);
    }

    #[test]
    fn size_mismatch_marks_extra_pixels_as_diff() {
        let a = solid_png(2, 2, [50, 50, 50, 255]);
        let b = solid_png(4, 2, [50, 50, 50, 255]);
        let d = compare_png(&a, &b, 0).unwrap();
        assert!(d.size_mismatch);
        assert_eq!(d.diff_pixels, 4);
        assert_eq!(d.total_pixels, 8);
        assert!((d.diff_percent - 50.0).abs() < 1e-6);
    }

    #[test]
    fn baseline_name_validation_rejects_traversal() {
        assert!(validate_baseline_name("login-screen_v1.0").is_ok());
        assert!(validate_baseline_name("").is_err());
        assert!(validate_baseline_name("../secret").is_err());
        assert!(validate_baseline_name("a/b").is_err());
        assert!(validate_baseline_name("a\\b").is_err());
        assert!(validate_baseline_name(".hidden").is_err());
    }
}
