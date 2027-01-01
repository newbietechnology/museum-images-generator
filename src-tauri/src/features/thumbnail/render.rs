use crate::features::thumbnail::dto::{
    YT_MAX_EXPORT_BYTES, YtCanvasAspect, YtColorGrade, YtFaceHarmonizationConfig,
    YtRenderedVariant, YtThumbnailBlueprint,
};
use crate::features::thumbnail::face_pipeline::PreparedUserFace;
use crate::features::thumbnail::harmonize::{composite_harmonized_face_rgb, harmonize_face_rgba};
use crate::model::error::AppError;
use crate::model::image::RgbColor;
use crate::services::file_ops::write_bytes_atomically;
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
