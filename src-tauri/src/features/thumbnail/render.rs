use crate::features::thumbnail::dto::{
    YT_MAX_EXPORT_BYTES, YtCanvasAspect, YtColorGrade, YtFaceHarmonizationConfig,
    YtRenderedVariant, YtThumbnailBlueprint,
};
use crate::features::thumbnail::face_pipeline::PreparedUserFace;
use crate::features::thumbnail::harmonize::{composite_harmonized_face_rgb, harmonize_face_rgba};
use crate::model::error::AppError;
use crate::model::image::RgbColor;
use crate::services::file_ops::{decode_image_base64_bytes, write_bytes_atomically};
use crate::services::image_ops::{ExtractedMetadata, encode_jpeg_mozjpeg, open_validated_reader};
use image::imageops::{FilterType, crop_imm, resize};
use image::{DynamicImage, RgbImage};
use rayon::prelude::*;
use std::path::Path;

const EXPORT_QUALITY_LADDER: &[u8] = &[92, 86, 80, 74, 68, 60, 52];

/// Cover-crops and resizes `src` to exact `(target_w, target_h)` preserving aspect ratio.
pub fn cover_resize_rgb(src: &RgbImage, target_w: u32, target_h: u32) -> RgbImage {
    let sw = src.width().max(1);
    let sh = src.height().max(1);
    if sw == target_w && sh == target_h {
        return src.clone();
    }

    let src_ratio = f64::from(sw) / f64::from(sh);
    let dst_ratio = f64::from(target_w) / f64::from(target_h);

    let (crop_x, crop_y, crop_w, crop_h) = if src_ratio > dst_ratio {
        let new_w = ((f64::from(sh) * dst_ratio).round() as u32).clamp(1, sw);
        ((sw - new_w) / 2, 0, new_w, sh)
    } else {
        let new_h = ((f64::from(sw) / dst_ratio).round() as u32).clamp(1, sh);
        (0, (sh - new_h) / 2, sw, new_h)
    };

    let cropped = crop_imm(src, crop_x, crop_y, crop_w, crop_h).to_image();
    resize(&cropped, target_w, target_h, FilterType::Lanczos3)
}

/// Applies deterministic `0 GB` VRAM color grading matching the VLM blueprint's `color_grade`.
pub fn apply_color_grade_rgb(img: &mut RgbImage, grade: YtColorGrade) {
    let (sat, contrast, r_gain, g_gain, b_gain) = match grade {
        YtColorGrade::Vibrant => (1.18_f32, 1.08_f32, 1.02_f32, 1.01_f32, 1.02_f32),
        YtColorGrade::CinematicWarm => (1.06, 1.12, 1.08, 1.01, 0.92),
        YtColorGrade::HighContrast => (1.10, 1.24, 1.02, 1.02, 1.02),
        YtColorGrade::CoolTech => (1.08, 1.10, 0.93, 1.01, 1.10),
    };

    img.as_mut().par_chunks_exact_mut(3).for_each(|px| {
        let r = f32::from(px[0]) / 255.0;
        let g = f32::from(px[1]) / 255.0;
        let b = f32::from(px[2]) / 255.0;

        let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        let sr = (luma + (r - luma) * sat) * r_gain;
        let sg = (luma + (g - luma) * sat) * g_gain;
        let sb = (luma + (b - luma) * sat) * b_gain;

        let cr = ((sr - 0.5) * contrast + 0.5).clamp(0.0, 1.0);
        let cg = ((sg - 0.5) * contrast + 0.5).clamp(0.0, 1.0);
        let cb = ((sb - 0.5) * contrast + 0.5).clamp(0.0, 1.0);

        px[0] = (cr * 255.0).round() as u8;
        px[1] = (cg * 255.0).round() as u8;
        px[2] = (cb * 255.0).round() as u8;
    });
}

/// Encodes an RGB thumbnail canvas as progressive mozjpeg strictly `< 2 MiB` (`FR-YT-07`).
pub fn encode_thumbnail_under_2mb(rgb: &RgbImage) -> Result<Vec<u8>, AppError> {
    let dynamic = DynamicImage::ImageRgb8(rgb.clone());
    let metadata = ExtractedMetadata::default();
    let white = RgbColor {
        r: 255,
        g: 255,
        b: 255,
    };

    let mut last_bytes = Vec::new();
    for &quality in EXPORT_QUALITY_LADDER {
        let encoded = encode_jpeg_mozjpeg(&dynamic, quality, white, true, &metadata)?;
        if encoded.len() < YT_MAX_EXPORT_BYTES {
            return Ok(encoded);
        }
        last_bytes = encoded;
    }

    Err(AppError::ErrValidation(format!(
        "Rendered thumbnail exceeded 2 MB limit ({} bytes)",
        last_bytes.len()
    )))
}

/// Deterministically renders a single VLM Thumbnail Blueprint into exact `1280×720` (`16:9`) or
/// `720×1280` (`9:16`) `< 2 MB` JPEG output, compositing the optional harmonized user face.
pub fn render_blueprint_variant(
    frame_path: &Path,
    blueprint: &YtThumbnailBlueprint,
    aspect: YtCanvasAspect,
    prepared_face: Option<&PreparedUserFace>,
    harmonization_cfg: &YtFaceHarmonizationConfig,
    output_path: &Path,
    index: usize,
) -> Result<YtRenderedVariant, AppError> {
    let bg_rgb = open_validated_reader(frame_path)?
        .decode()
        .map_err(|err| {
            AppError::ErrImageDecode(format!(
                "Failed to decode blueprint frame '{}': {err}",
                frame_path.display()
            ))
        })?
        .to_rgb8();

    let (target_w, target_h) = aspect.dimensions();
    let mut background_path: Option<String> = None;
    let mut face_layer_path: Option<String> = None;

    let mut canvas = match (prepared_face, blueprint.face_placement.to_face_placement()) {
        (Some(face), Some(placement)) => {
            let harmonized =
                harmonize_face_rgba(&face.cutout_rgba, &bg_rgb, placement, harmonization_cfg)?;
            let (composited, _) = composite_harmonized_face_rgb(
                &bg_rgb,
                &harmonized,
                aspect,
                placement,
                harmonization_cfg.height_fraction,
            )?;

            // Emit clean background + harmonized face PNG alongside baked variant for editable FaceLayer.
            if let Some(stem) = output_path.file_stem().and_then(|s| s.to_str()) {
                let parent = output_path.parent().unwrap_or_else(|| Path::new("."));
                let bg_out = parent.join(format!("{stem}_bg.jpg"));
                let face_out = parent.join(format!("{stem}_face.png"));

                let mut clean_bg = cover_resize_rgb(&bg_rgb, target_w, target_h);
                apply_color_grade_rgb(&mut clean_bg, blueprint.color_grade);
                apply_accent_bar(&mut clean_bg, &blueprint.accent_hex);
                let bg_encoded = encode_thumbnail_under_2mb(&clean_bg)?;
                write_bytes_atomically(&bg_out, &bg_encoded)?;

                let mut face_png_bytes = Vec::new();
                DynamicImage::ImageRgba8(harmonized)
                    .write_to(
                        &mut std::io::Cursor::new(&mut face_png_bytes),
                        image::ImageFormat::Png,
                    )
                    .map_err(|err| {
                        AppError::ErrOutputNotWritable(format!(
                            "Failed to encode harmonized face layer PNG: {err}"
                        ))
                    })?;
                write_bytes_atomically(&face_out, &face_png_bytes)?;

                background_path = Some(bg_out.to_string_lossy().into_owned());
                face_layer_path = Some(face_out.to_string_lossy().into_owned());
            }

            composited
        }
        _ => cover_resize_rgb(&bg_rgb, target_w, target_h),
    };

    apply_color_grade_rgb(&mut canvas, blueprint.color_grade);
    apply_accent_bar(&mut canvas, &blueprint.accent_hex);

    let encoded = encode_thumbnail_under_2mb(&canvas)?;
    write_bytes_atomically(output_path, &encoded)?;

    let aspect_ratio = match aspect {
        YtCanvasAspect::Landscape16x9 => "16:9".to_string(),
        YtCanvasAspect::Portrait9x16 => "9:16".to_string(),
    };

    Ok(YtRenderedVariant {
        id: format!("thumb-{}", index + 1),
        index,
        title: blueprint.headline.clone(),
        headline: blueprint.headline.clone(),
        output_path: output_path.to_string_lossy().into_owned(),
        background_path,
        face_layer_path,
        width: target_w,
        height: target_h,
        size_bytes: encoded.len() as u64,
        aspect_ratio,
        template_id: blueprint
            .template_id
            .frontend_template_id(aspect)
            .to_string(),
        blueprint: blueprint.clone(),
    })
}

/// Builds a clean scene prompt for optional `P1` `FLUX.2-klein-4B` generative rendering.
/// Explicitly suppresses baked-in text so Konva vector headlines stay crisp in `Edit`.
pub fn build_generative_prompt(
    blueprint: &YtThumbnailBlueprint,
    video_title: &str,
    custom_instructions: &str,
    aspect: YtCanvasAspect,
) -> String {
    let mood = match blueprint.color_grade {
        YtColorGrade::Vibrant => "vibrant punchy studio lighting, saturated clean colors",
        YtColorGrade::CinematicWarm => "cinematic warm golden key light, filmic depth of field",
        YtColorGrade::HighContrast => {
            "dramatic high contrast rim lighting, crisp subject separation"
        }
        YtColorGrade::CoolTech => "modern cool cyan-blue tech studio lighting, crisp bokeh",
    };
    let framing = match aspect {
        YtCanvasAspect::Landscape16x9 => "widescreen 16:9 YouTube thumbnail background composition",
        YtCanvasAspect::Portrait9x16 => "vertical 9:16 YouTube Shorts cover background composition",
    };
    let extra = custom_instructions.trim();
    if extra.is_empty() {
        format!(
            "{framing} inspired by '{}', {mood}, ultra sharp focal subject, clean negative space, no text, no letters, no watermark",
            video_title.trim()
        )
    } else {
        format!(
            "{framing} inspired by '{}', {mood}, {extra}, clean negative space, no text, no letters, no watermark",
            video_title.trim()
        )
    }
}

/// Describes a mask bounding box as a spatial prompt cue (e.g., `"upper-right"`).
pub fn describe_mask_region(
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    canvas_w: u32,
    canvas_h: u32,
) -> String {
    let cw = f64::from(canvas_w.max(1));
    let ch = f64::from(canvas_h.max(1));
    let cx = (x + w * 0.5) / cw;
    let cy = (y + h * 0.5) / ch;

    let horiz = if cx < 0.36 {
        "left"
    } else if cx > 0.64 {
        "right"
    } else {
        "center"
    };
    let vert = if cy < 0.36 {
        "upper"
    } else if cy > 0.64 {
        "lower"
    } else {
        "middle"
    };

    if vert == "middle" && horiz == "center" {
        "center".to_string()
    } else if vert == "middle" {
        horiz.to_string()
    } else if horiz == "center" {
        vert.to_string()
    } else {
        format!("{vert}-{horiz}")
    }
}

/// Builds a region-targeted prompt for `FLUX.2-klein-4B` masked area edits while suppressing text.
pub fn build_masked_generative_prompt(
    blueprint: &YtThumbnailBlueprint,
    video_title: &str,
    instruction: &str,
    aspect: YtCanvasAspect,
    region_hint: Option<&str>,
) -> String {
    let base = build_generative_prompt(blueprint, video_title, "", aspect);
    let region = region_hint
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("selected");
    let edit = instruction.trim();
    format!(
        "Edit the {region} region of this thumbnail image to {edit}, matching scene lighting and perspective seamlessly while preserving surrounding composition, {base}"
    )
}

/// Decodes a binary/alpha Base64 PNG selection mask into a feathered `[0.0, 1.0]` alpha map
/// sized strictly to `(target_w, target_h)`.
pub fn decode_mask_alpha_map(
    mask_base64: &str,
    target_w: u32,
    target_h: u32,
) -> Result<Vec<f32>, AppError> {
    let raw_bytes = decode_image_base64_bytes(mask_base64)?;
    let decoded = image::load_from_memory(&raw_bytes)
        .map_err(|err| AppError::ErrImageDecode(format!("Failed to decode selection mask: {err}")))?
        .to_rgba8();

    let resized = if decoded.width() == target_w && decoded.height() == target_h {
        decoded
    } else {
        resize(&decoded, target_w, target_h, FilterType::Triangle)
    };

    let w = target_w as usize;
    let h = target_h as usize;
    let mut alpha = Vec::with_capacity(w * h);
    let mut has_active_pixel = false;
    for px in resized.pixels() {
        // Supports both white-on-transparent canvas exports and opaque white-on-black masks.
        let luma = (f32::from(px[0]) + f32::from(px[1]) + f32::from(px[2])) / (3.0 * 255.0);
        let weight = luma * (f32::from(px[3]) / 255.0);
        if weight > 0.05 {
            has_active_pixel = true;
        }
        alpha.push(weight.clamp(0.0, 1.0));
    }

    if !has_active_pixel {
        return Err(AppError::ErrValidation(
            "Selection mask does not contain any painted area".to_string(),
        ));
    }

    Ok(feather_alpha_box_blur(&alpha, w, h, 6))
}

fn feather_alpha_box_blur(src: &[f32], width: usize, height: usize, radius: usize) -> Vec<f32> {
    if width == 0 || height == 0 || radius == 0 {
        return src.to_vec();
    }
    let r = radius
        .min(width.saturating_sub(1))
        .min(height.saturating_sub(1));
    if r == 0 {
        return src.to_vec();
    }

    // Horizontal pass
    let mut horiz = vec![0.0_f32; width * height];
    for y in 0..height {
        let row = &src[y * width..(y + 1) * width];
        let out = &mut horiz[y * width..(y + 1) * width];
        for (x, slot) in out.iter_mut().enumerate() {
            let start = x.saturating_sub(r);
            let end = (x + r).min(width - 1);
            let sum: f32 = row[start..=end].iter().sum();
            *slot = sum / ((end - start + 1) as f32);
        }
    }

    // Vertical pass
    let mut blurred = vec![0.0_f32; width * height];
    for y in 0..height {
        let start = y.saturating_sub(r);
        let end = (y + r).min(height - 1);
        let denom = (end - start + 1) as f32;
        for x in 0..width {
            let mut sum = 0.0_f32;
            for yy in start..=end {
                sum += horiz[yy * width + x];
            }
            blurred[y * width + x] = (sum / denom).clamp(0.0, 1.0);
        }
    }

    blurred
}

/// Blends `generated_rgb` into `base_rgb` strictly inside the feathered `alpha_map` (`[0.0, 1.0]`).
pub fn composite_masked_edit_rgb(
    base_rgb: &RgbImage,
    generated_rgb: &RgbImage,
    alpha_map: &[f32],
) -> Result<RgbImage, AppError> {
    let expected = (base_rgb.width() as usize) * (base_rgb.height() as usize);
    if base_rgb.dimensions() != generated_rgb.dimensions() || alpha_map.len() != expected {
        return Err(AppError::ErrValidation(
            "Masked composite dimensions do not match target canvas".to_string(),
        ));
    }

    let mut out = base_rgb.clone();
    let gen_raw = generated_rgb.as_raw();
    out.as_mut()
        .par_chunks_exact_mut(3)
        .enumerate()
        .for_each(|(idx, dst)| {
            let a = alpha_map[idx].clamp(0.0, 1.0);
            if a <= 0.001 {
                return;
            }
            let inv = 1.0 - a;
            let base_i = idx * 3;
            dst[0] = (f32::from(dst[0]) * inv + f32::from(gen_raw[base_i]) * a).round() as u8;
            dst[1] = (f32::from(dst[1]) * inv + f32::from(gen_raw[base_i + 1]) * a).round() as u8;
            dst[2] = (f32::from(dst[2]) * inv + f32::from(gen_raw[base_i + 2]) * a).round() as u8;
        });

    Ok(out)
}

/// Composites a `stable-diffusion.cpp` edit strictly into the user's feathered selection mask
/// over `base_frame_path` and saves exact `1280×720` or `720×1280` `< 2 MiB` mozjpeg atomically.
pub fn finalize_masked_generated_variant(
    base_frame_path: &Path,
    generated_path: &Path,
    mask_base64: &str,
    blueprint: &YtThumbnailBlueprint,
    aspect: YtCanvasAspect,
    output_path: &Path,
    index: usize,
) -> Result<YtRenderedVariant, AppError> {
    let base_src = open_validated_reader(base_frame_path)?
        .decode()
        .map_err(|err| {
            AppError::ErrImageDecode(format!(
                "Failed to decode base thumbnail '{}': {err}",
                base_frame_path.display()
            ))
        })?
        .to_rgb8();
    let gen_src = open_validated_reader(generated_path)?
        .decode()
        .map_err(|err| {
            AppError::ErrImageDecode(format!(
                "Failed to decode generated edit '{}': {err}",
                generated_path.display()
            ))
        })?
        .to_rgb8();

    let (target_w, target_h) = aspect.dimensions();
    let base_canvas = cover_resize_rgb(&base_src, target_w, target_h);
    let gen_canvas = cover_resize_rgb(&gen_src, target_w, target_h);
    let alpha_map = decode_mask_alpha_map(mask_base64, target_w, target_h)?;
    let composited = composite_masked_edit_rgb(&base_canvas, &gen_canvas, &alpha_map)?;

    let encoded = encode_thumbnail_under_2mb(&composited)?;
    write_bytes_atomically(output_path, &encoded)?;

    let aspect_ratio = match aspect {
        YtCanvasAspect::Landscape16x9 => "16:9".to_string(),
        YtCanvasAspect::Portrait9x16 => "9:16".to_string(),
    };

    Ok(YtRenderedVariant {
        id: format!("thumb-{}", index + 1),
        index,
        title: blueprint.headline.clone(),
        headline: blueprint.headline.clone(),
        output_path: output_path.to_string_lossy().into_owned(),
        background_path: None,
        face_layer_path: None,
        width: target_w,
        height: target_h,
        size_bytes: encoded.len() as u64,
        aspect_ratio,
        template_id: blueprint
            .template_id
            .frontend_template_id(aspect)
            .to_string(),
        blueprint: blueprint.clone(),
    })
}

/// Post-processes a raw image produced by `stable-diffusion.cpp` into exact `1280×720` (`16:9`)
/// or `720×1280` (`9:16`) `< 2 MiB` mozjpeg output saved atomically (`FR-YT-05`, `FR-YT-07`).
pub fn finalize_generated_variant(
    generated_path: &Path,
    blueprint: &YtThumbnailBlueprint,
    aspect: YtCanvasAspect,
    output_path: &Path,
    index: usize,
) -> Result<YtRenderedVariant, AppError> {
    let rgb = open_validated_reader(generated_path)?
        .decode()
        .map_err(|err| {
            AppError::ErrImageDecode(format!(
                "Failed to decode generated thumbnail '{}': {err}",
                generated_path.display()
            ))
        })?
        .to_rgb8();

    let (target_w, target_h) = aspect.dimensions();
    let mut canvas = cover_resize_rgb(&rgb, target_w, target_h);
    apply_accent_bar(&mut canvas, &blueprint.accent_hex);

    let encoded = encode_thumbnail_under_2mb(&canvas)?;
    write_bytes_atomically(output_path, &encoded)?;

    let aspect_ratio = match aspect {
        YtCanvasAspect::Landscape16x9 => "16:9".to_string(),
        YtCanvasAspect::Portrait9x16 => "9:16".to_string(),
    };

    Ok(YtRenderedVariant {
        id: format!("thumb-{}", index + 1),
        index,
        title: blueprint.headline.clone(),
        headline: blueprint.headline.clone(),
        output_path: output_path.to_string_lossy().into_owned(),
        background_path: None,
        face_layer_path: None,
        width: target_w,
        height: target_h,
        size_bytes: encoded.len() as u64,
        aspect_ratio,
        template_id: blueprint
            .template_id
            .frontend_template_id(aspect)
            .to_string(),
        blueprint: blueprint.clone(),
    })
}

fn apply_accent_bar(canvas: &mut RgbImage, accent_hex: &str) {
    let Some((r, g, b)) = parse_hex_rgb(accent_hex) else {
        return;
    };
    let bar_h = (canvas.height() / 90).max(4);
    let start_y = canvas.height().saturating_sub(bar_h);
    for y in start_y..canvas.height() {
        for x in 0..canvas.width() {
            canvas.put_pixel(x, y, image::Rgb([r, g, b]));
        }
    }
}

fn parse_hex_rgb(hex: &str) -> Option<(u8, u8, u8)> {
    let stripped = hex.trim().strip_prefix('#').unwrap_or(hex.trim());
    if stripped.len() != 6 || !stripped.is_ascii() {
        return None;
    }
    let r = u8::from_str_radix(&stripped[0..2], 16).ok()?;
    let g = u8::from_str_radix(&stripped[2..4], 16).ok()?;
    let b = u8::from_str_radix(&stripped[4..6], 16).ok()?;
    Some((r, g, b))
}
