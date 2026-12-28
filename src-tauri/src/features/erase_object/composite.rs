use crate::features::erase_object::dto::MaskRect;
use crate::model::error::AppError;
use image::imageops::{FilterType, resize};
use image::{DynamicImage, GrayImage, Rgb, RgbImage, Rgba, RgbaImage};
use std::borrow::Cow;

/// Applies a separable square morphological dilation (`radius_px`) to a binary grayscale mask.
pub fn dilate_binary_mask(mask: &GrayImage, radius_px: u8) -> GrayImage {
    let (width, height) = mask.dimensions();
    if radius_px == 0 || width == 0 || height == 0 {
        return mask.clone();
    }

    let w = width as usize;
    let h = height as usize;
    let r = usize::from(radius_px);
    let src = mask.as_raw();

    let mut horiz = vec![0_u8; w * h];
    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            let start = x.saturating_sub(r);
            let end = (x + r).min(w - 1);
            let mut max_v = 0_u8;
            for &v in &src[row + start..=row + end] {
                if v > max_v {
                    max_v = v;
                    if max_v == 255 {
                        break;
                    }
                }
            }
            horiz[row + x] = max_v;
        }
    }

    let mut out = vec![0_u8; w * h];
    for y in 0..h {
        let start_y = y.saturating_sub(r);
        let end_y = (y + r).min(h - 1);
        let row = y * w;
        for x in 0..w {
            let mut max_v = 0_u8;
            for sy in start_y..=end_y {
                let v = horiz[sy * w + x];
                if v > max_v {
                    max_v = v;
                    if max_v == 255 {
                        break;
                    }
                }
            }
            out[row + x] = max_v;
        }
    }

    GrayImage::from_raw(width, height, out).unwrap_or_else(|| mask.clone())
}

/// Applies separable Gaussian feathering (`radius_px`) to a grayscale mask for seamless blending.
pub fn feather_inpaint_mask(mask: &GrayImage, radius_px: u8) -> GrayImage {
    let (width, height) = mask.dimensions();
    if radius_px == 0 || width == 0 || height == 0 {
        return mask.clone();
    }

    let src = mask.as_raw();
    if src.iter().all(|&p| p == 0) || src.iter().all(|&p| p == 255) {
        return mask.clone();
    }

    let w = width as usize;
    let h = height as usize;
    let r = usize::from(radius_px);
    let kernel = build_gaussian_kernel(r);

    let mut horiz = vec![0.0_f32; w * h];
    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            let mut sum = 0.0_f32;
            for (k_idx, &weight) in kernel.iter().enumerate() {
                let offset = k_idx as isize - r as isize;
                let sx = clamp_index(x as isize + offset, w);
                sum += f32::from(src[row + sx]) * weight;
            }
            horiz[row + x] = sum;
        }
    }

    let mut out = vec![0_u8; w * h];
    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            let mut sum = 0.0_f32;
            for (k_idx, &weight) in kernel.iter().enumerate() {
                let offset = k_idx as isize - r as isize;
                let sy = clamp_index(y as isize + offset, h);
                sum += horiz[sy * w + x] * weight;
            }
            out[row + x] = sum.clamp(0.0, 255.0).round() as u8;
        }
    }

    GrayImage::from_raw(width, height, out).unwrap_or_else(|| mask.clone())
}

/// Composites `inpainted_patch` directly into `target` in place within `crop_rect` using dilated
/// and feathered `binary_mask_crop`, preserving all untouched pixels (`alpha == 0`) at 100%
/// original fidelity without cloning the full-resolution image.
pub fn composite_inpainted_patch_in_place(
    target: &mut RgbImage,
    inpainted_patch: &RgbImage,
    crop_rect: MaskRect,
    binary_mask_crop: &GrayImage,
    dilate_px: u8,
    feather_px: u8,
) -> Result<(), AppError> {
    let (src_w, src_h) = target.dimensions();
    if crop_rect.width == 0
        || crop_rect.height == 0
        || crop_rect.x.saturating_add(crop_rect.width) > src_w
        || crop_rect.y.saturating_add(crop_rect.height) > src_h
    {
        return Err(AppError::ErrValidation(
            "Crop rectangle exceeds source image bounds during compositing".to_string(),
        ));
    }
    if binary_mask_crop.dimensions() != (crop_rect.width, crop_rect.height) {
        return Err(AppError::ErrValidation(format!(
            "Mask crop dimensions {}x{} do not match crop rect {}x{}",
            binary_mask_crop.width(),
            binary_mask_crop.height(),
            crop_rect.width,
            crop_rect.height
        )));
    }
    if inpainted_patch.width() == 0 || inpainted_patch.height() == 0 {
        return Err(AppError::ErrImageDecode(
            "Inpainted patch has zero width or height".to_string(),
        ));
    }

    let resized_patch: Cow<'_, RgbImage> =
        if inpainted_patch.dimensions() == (crop_rect.width, crop_rect.height) {
            Cow::Borrowed(inpainted_patch)
        } else {
            Cow::Owned(resize(
                inpainted_patch,
                crop_rect.width,
                crop_rect.height,
                FilterType::Lanczos3,
            ))
        };

    let dilated = dilate_binary_mask(binary_mask_crop, dilate_px);
    let blend_mask = feather_inpaint_mask(&dilated, feather_px);

    for cy in 0..crop_rect.height {
        let sy = crop_rect.y + cy;
        for cx in 0..crop_rect.width {
            let alpha_u8 = blend_mask.get_pixel(cx, cy).0[0];
            if alpha_u8 == 0 {
                continue;
            }
            let sx = crop_rect.x + cx;
            let patch_px = resized_patch.get_pixel(cx, cy).0;
            if alpha_u8 == 255 {
                target.put_pixel(sx, sy, Rgb(patch_px));
            } else {
                let src_px = target.get_pixel(sx, sy).0;
                let a = f32::from(alpha_u8) / 255.0_f32;
                let inv_a = 1.0_f32 - a;
                let blended = [
                    (f32::from(src_px[0]) * inv_a + f32::from(patch_px[0]) * a)
                        .round()
                        .clamp(0.0, 255.0) as u8,
                    (f32::from(src_px[1]) * inv_a + f32::from(patch_px[1]) * a)
                        .round()
                        .clamp(0.0, 255.0) as u8,
                    (f32::from(src_px[2]) * inv_a + f32::from(patch_px[2]) * a)
                        .round()
                        .clamp(0.0, 255.0) as u8,
                ];
                target.put_pixel(sx, sy, Rgb(blended));
            }
        }
    }

    Ok(())
}

/// Composites `inpainted_patch` back into `source` within `crop_rect` using dilated & feathered
/// `binary_mask_crop`, preserving all untouched pixels (`alpha == 0`) at 100% original fidelity.
pub fn composite_inpainted_patch(
    source: &RgbImage,
    inpainted_patch: &RgbImage,
    crop_rect: MaskRect,
    binary_mask_crop: &GrayImage,
    dilate_px: u8,
    feather_px: u8,
) -> Result<RgbImage, AppError> {
    let mut out = source.clone();
    composite_inpainted_patch_in_place(
        &mut out,
        inpainted_patch,
        crop_rect,
        binary_mask_crop,
        dilate_px,
        feather_px,
    )?;
    Ok(out)
}

/// Extracts the alpha channel when `image` has at least one non-opaque pixel (`alpha < 255`).
pub fn extract_non_opaque_alpha(image: &DynamicImage) -> Option<GrayImage> {
    if !image.color().has_alpha() {
        return None;
    }
    let rgba_owned;
    let rgba = if let Some(borrowed) = image.as_rgba8() {
        borrowed
    } else {
        rgba_owned = image.to_rgba8();
        &rgba_owned
    };
    if rgba.pixels().all(|p| p.0[3] == 255) {
        return None;
    }
    let alpha_bytes: Vec<u8> = rgba.pixels().map(|p| p.0[3]).collect();
    GrayImage::from_raw(rgba.width(), rgba.height(), alpha_bytes)
}

/// Recombines an inpainted `RgbImage` with an optional original alpha channel.
pub fn recombine_source_alpha(
    rgb: RgbImage,
    source_alpha: Option<&GrayImage>,
) -> Result<DynamicImage, AppError> {
    let Some(alpha) = source_alpha else {
        return Ok(DynamicImage::ImageRgb8(rgb));
    };
    if rgb.dimensions() != alpha.dimensions() {
        return Err(AppError::ErrValidation(
            "Inpainted RGB dimensions do not match source alpha dimensions".to_string(),
        ));
    }

    let (w, h) = rgb.dimensions();
    let mut rgba = RgbaImage::new(w, h);
    for (dst, (rgb_px, alpha_px)) in rgba.pixels_mut().zip(rgb.pixels().zip(alpha.pixels())) {
        let [r, g, b] = rgb_px.0;
        *dst = Rgba([r, g, b, alpha_px.0[0]]);
    }
    Ok(DynamicImage::ImageRgba8(rgba))
}

fn build_gaussian_kernel(radius: usize) -> Vec<f32> {
    let sigma = (radius as f32 / 2.0_f32).max(0.5_f32);
    let denom = 2.0_f32 * sigma * sigma;
    let mut kernel = Vec::with_capacity(radius * 2 + 1);
    let mut sum = 0.0_f32;
    for i in 0..=(radius * 2) {
        let dist = i as f32 - radius as f32;
        let w = (-(dist * dist) / denom).exp();
        kernel.push(w);
        sum += w;
    }
    if sum > 0.0 {
        for w in &mut kernel {
            *w /= sum;
        }
    }
    kernel
}

fn clamp_index(idx: isize, len: usize) -> usize {
    if idx <= 0 {
        0
    } else if (idx as usize) >= len {
        len - 1
    } else {
        idx as usize
    }
}
