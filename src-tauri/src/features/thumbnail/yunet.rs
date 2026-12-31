use crate::features::thumbnail::dto::{YtFaceBox, YtFaceLandmarks};
use crate::model::error::AppError;
use crate::services::ort_runtime::OrtInferenceError;
use image::DynamicImage;
use image::imageops::{FilterType, resize};
use ort::session::Session;
use ort::value::{Tensor, ValueType};

/// Default maximum input edge length for dynamic-shape `YuNet` inference (`<= 640px`).
pub const YUNET_MAX_INPUT_EDGE: u32 = 640;

/// Maximum static input dimension accepted from a `YuNet` ONNX graph to bound laptop RAM/VRAM.
const MAX_YUNET_DIM: u32 = 1280;

/// Spatial stride alignment required by `YuNet`'s 3-level FPN (`{8, 16, 32}`).
const YUNET_STRIDE_ALIGN: u32 = 32;

/// Canonical `YuNet` feature pyramid strides.
const YUNET_STRIDES: [u32; 3] = [8, 16, 32];

/// Preprocessed BGR `[0, 255]` NCHW tensor plus coordinate unscaling factors for `YuNet`.
#[derive(Debug, Clone, PartialEq)]
pub struct YuNetPreprocessedInput {
    pub tensor: Vec<f32>,
    pub padded_width: u32,
    pub padded_height: u32,
    pub scale_x: f32,
    pub scale_y: f32,
}

/// Borrowed raw output slices for one `YuNet` feature pyramid stride (`8`, `16`, or `32`).
#[derive(Debug, Clone, Copy)]
pub struct YuNetStrideOutputs<'a> {
    pub stride: u32,
    pub cls: &'a [f32],
    pub obj: &'a [f32],
    pub bbox: &'a [f32],
    pub kps: &'a [f32],
}

/// All 3 stride levels extracted from a `YuNet` ONNX inference run.
#[derive(Debug, Clone, Copy)]
pub struct YuNetRawOutputs<'a> {
    pub strides: [YuNetStrideOutputs<'a>; 3],
}

/// Execution seam implemented by `ort::session::Session` (and test doubles) for `YuNet`
/// face detection (`FR-YT-03`).
pub trait YuNetFaceSession {
    fn detect_faces(
        &mut self,
        image: &DynamicImage,
        score_threshold: f32,
        nms_iou_threshold: f32,
    ) -> Result<Vec<YtFaceBox>, OrtInferenceError>;
}

impl YuNetFaceSession for Session {
    fn detect_faces(
        &mut self,
        image: &DynamicImage,
        score_threshold: f32,
        nms_iou_threshold: f32,
    ) -> Result<Vec<YtFaceBox>, OrtInferenceError> {
        let (input_name, declared_shape) = inspect_first_input(self);
        let preprocessed = preprocess_yunet_bgr_nchw(image, declared_shape.as_deref())?;

        let input_tensor = Tensor::from_array((
            [
                1usize,
                3usize,
                preprocessed.padded_height as usize,
                preprocessed.padded_width as usize,
            ],
            preprocessed.tensor.into_boxed_slice(),
        ))?;

        let output_names: Vec<String> = self
            .outputs()
            .iter()
            .map(|o| o.name().to_string())
            .collect();

        let outputs = self.run(ort::inputs![input_name.as_str() => input_tensor])?;
        if outputs.len() < 12 {
            return Err(OrtInferenceError::Execution(format!(
                "YuNet ONNX model returned {} output tensor(s), expected 12",
                outputs.len()
            )));
        }

        let mut extracted = Vec::with_capacity(12);
        for idx in 0..12 {
            let name = output_names.get(idx).cloned().unwrap_or_default();
            let (_, data) = outputs[idx].try_extract_tensor::<f32>()?;
            extracted.push((name, data));
        }

        let find_slice = |expected_name: &str, fallback_idx: usize| -> Result<&[f32], AppError> {
            extracted
                .iter()
                .find(|(name, _)| name == expected_name)
                .or_else(|| extracted.get(fallback_idx))
                .map(|(_, data)| *data)
                .ok_or_else(|| {
                    AppError::ErrImageDecode(format!(
                        "Missing required YuNet output tensor '{expected_name}'"
                    ))
                })
        };

        // OpenCV YuNet canonical output order: cls_{8,16,32}, obj_{8,16,32}, bbox_{8,16,32}, kps_{8,16,32}
        let raw = YuNetRawOutputs {
            strides: [
                YuNetStrideOutputs {
                    stride: 8,
                    cls: find_slice("cls_8", 0)?,
                    obj: find_slice("obj_8", 3)?,
                    bbox: find_slice("bbox_8", 6)?,
                    kps: find_slice("kps_8", 9)?,
                },
                YuNetStrideOutputs {
                    stride: 16,
                    cls: find_slice("cls_16", 1)?,
                    obj: find_slice("obj_16", 4)?,
                    bbox: find_slice("bbox_16", 7)?,
                    kps: find_slice("kps_16", 10)?,
                },
                YuNetStrideOutputs {
                    stride: 32,
                    cls: find_slice("cls_32", 2)?,
                    obj: find_slice("obj_32", 5)?,
                    bbox: find_slice("bbox_32", 8)?,
                    kps: find_slice("kps_32", 11)?,
                },
            ],
        };

        let faces = decode_yunet_outputs(
            &raw,
            YuNetDecodeParams {
                padded_w: preprocessed.padded_width,
                padded_h: preprocessed.padded_height,
                orig_w: image.width(),
                orig_h: image.height(),
                scale_x: preprocessed.scale_x,
                scale_y: preprocessed.scale_y,
                score_threshold,
                nms_iou_threshold,
            },
        )?;
        Ok(faces)
    }
}

pub(crate) fn inspect_first_input(session: &Session) -> (String, Option<Vec<i64>>) {
    let Some(first) = session.inputs().first() else {
        return ("input".to_string(), None);
    };
    let name = first.name().to_string();
    let shape = match first.dtype() {
        ValueType::Tensor { shape, .. } => Some(shape.iter().copied().collect()),
        _ => None,
    };
    (name, shape)
}

/// Preprocesses `image` into an unnormalized BGR `[0, 255]` NCHW `f32` tensor for `YuNet`.
///
/// - When `declared_input_shape` specifies static `[_, _, H, W]`, resizes directly to `(W, H)`.
/// - Otherwise scales down so `max(W, H) <= 640` and right/bottom zero-pads to multiples of `32`.
pub fn preprocess_yunet_bgr_nchw(
    image: &DynamicImage,
    declared_input_shape: Option<&[i64]>,
) -> Result<YuNetPreprocessedInput, AppError> {
    let src_w = image.width();
    let src_h = image.height();
    if src_w == 0 || src_h == 0 {
        return Err(AppError::ErrImageDecode(
            "Cannot preprocess a zero-sized image for YuNet face detection".to_string(),
        ));
    }

    let (resized_w, resized_h, padded_w, padded_h) = match declared_input_shape {
        Some([_, _, h, w]) if *h > 0 && *w > 0 => {
            let static_w = u32::try_from(*w).map_err(|_| {
                AppError::ErrValidation(format!("Invalid YuNet static input width: {w}"))
            })?;
            let static_h = u32::try_from(*h).map_err(|_| {
                AppError::ErrValidation(format!("Invalid YuNet static input height: {h}"))
            })?;
            if static_w > MAX_YUNET_DIM || static_h > MAX_YUNET_DIM {
                return Err(AppError::ErrValidation(format!(
                    "YuNet static input dimensions {static_w}x{static_h} exceed limit {MAX_YUNET_DIM}"
                )));
            }
            (static_w, static_h, static_w, static_h)
        }
        _ => {
            let max_edge = src_w.max(src_h);
            let (rw, rh) = if max_edge > YUNET_MAX_INPUT_EDGE {
                let ratio = (YUNET_MAX_INPUT_EDGE as f32) / (max_edge as f32);
                (
                    ((src_w as f32) * ratio).round().max(1.0) as u32,
                    ((src_h as f32) * ratio).round().max(1.0) as u32,
                )
            } else {
                (src_w, src_h)
            };
            let pw = rw.div_ceil(YUNET_STRIDE_ALIGN) * YUNET_STRIDE_ALIGN;
            let ph = rh.div_ceil(YUNET_STRIDE_ALIGN) * YUNET_STRIDE_ALIGN;
            (rw, rh, pw, ph)
        }
    };

    let rgb = image.to_rgb8();
    let working = if src_w == resized_w && src_h == resized_h {
        rgb
    } else {
        resize(&rgb, resized_w, resized_h, FilterType::Triangle)
    };

    let plane_len = (padded_w as usize)
        .checked_mul(padded_h as usize)
        .ok_or_else(|| {
            AppError::ErrValidation("YuNet tensor spatial size overflowed".to_string())
        })?;
    let total_len = plane_len.checked_mul(3).ok_or_else(|| {
        AppError::ErrValidation("YuNet tensor channel size overflowed".to_string())
    })?;

    let mut tensor = vec![0.0_f32; total_len];
    let (plane_b, rest) = tensor.split_at_mut(plane_len);
    let (plane_g, plane_r) = rest.split_at_mut(plane_len);

    // YuNet expects raw BGR values in [0.0, 255.0] with zero padding on the right/bottom edges.
    let dst_stride = padded_w as usize;
    let src_stride = resized_w as usize;
    let src_raw = working.as_raw();
    for y in 0..(resized_h as usize) {
        let src_row = &src_raw[y * src_stride * 3..(y + 1) * src_stride * 3];
        let dst_offset = y * dst_stride;
        for (x, px) in src_row.as_chunks::<3>().0.iter().enumerate() {
            let idx = dst_offset + x;
            plane_b[idx] = f32::from(px[2]);
            plane_g[idx] = f32::from(px[1]);
            plane_r[idx] = f32::from(px[0]);
        }
    }

    Ok(YuNetPreprocessedInput {
        tensor,
        padded_width: padded_w,
        padded_height: padded_h,
        scale_x: (src_w as f32) / (resized_w as f32),
        scale_y: (src_h as f32) / (resized_h as f32),
    })
}

/// Spatial geometry and threshold parameters for decoding raw `YuNet` stride tensors.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct YuNetDecodeParams {
    pub padded_w: u32,
    pub padded_h: u32,
    pub orig_w: u32,
    pub orig_h: u32,
    pub scale_x: f32,
    pub scale_y: f32,
    pub score_threshold: f32,
    pub nms_iou_threshold: f32,
}

/// Decodes multi-stride OpenCV `YuNet` output tensors into NMS-filtered [`YtFaceBox`]es
/// mapped back to original `(orig_w, orig_h)` coordinates.
pub fn decode_yunet_outputs(
    outputs: &YuNetRawOutputs<'_>,
    params: YuNetDecodeParams,
) -> Result<Vec<YtFaceBox>, AppError> {
    let YuNetDecodeParams {
        padded_w,
        padded_h,
        orig_w,
        orig_h,
        scale_x,
        scale_y,
        score_threshold,
        nms_iou_threshold,
    } = params;
    if padded_w == 0 || padded_h == 0 || orig_w == 0 || orig_h == 0 {
        return Err(AppError::ErrValidation(
            "YuNet decode dimensions must be non-zero".to_string(),
        ));
    }

    let threshold = score_threshold.clamp(0.05, 0.99);
    let iou_threshold = nms_iou_threshold.clamp(0.05, 0.95);
    let max_x = orig_w as f32;
    let max_y = orig_h as f32;
    let mut candidates: Vec<YtFaceBox> = Vec::new();

    for (level_idx, level) in outputs.strides.iter().enumerate() {
        let stride = if level.stride > 0 {
            level.stride
        } else {
            YUNET_STRIDES[level_idx]
        };
        let cols = (padded_w / stride) as usize;
        let rows = (padded_h / stride) as usize;
        let expected_anchors = cols.saturating_mul(rows);
        if expected_anchors == 0 {
            continue;
        }
        if level.cls.len() < expected_anchors
            || level.obj.len() < expected_anchors
            || level.bbox.len() < expected_anchors * 4
            || level.kps.len() < expected_anchors * 10
        {
            return Err(AppError::ErrImageDecode(format!(
                "YuNet stride-{stride} outputs shorter than expected {expected_anchors} anchors"
            )));
        }

        let stride_f = stride as f32;
        for row in 0..rows {
            for col in 0..cols {
                let idx = row * cols + col;
                let cls = sanitize_unit(level.cls[idx]);
                let obj = sanitize_unit(level.obj[idx]);
                // Exact OpenCV FaceDetectorYNImpl::postProcess confidence formula.
                let score = (cls * obj).sqrt();
                if score < threshold {
                    continue;
                }

                let b = idx * 4;
                let dx = sanitize_finite(level.bbox[b]);
                let dy = sanitize_finite(level.bbox[b + 1]);
                let dw = sanitize_finite(level.bbox[b + 2]).clamp(-10.0, 10.0);
                let dh = sanitize_finite(level.bbox[b + 3]).clamp(-10.0, 10.0);

                let cx = ((col as f32) + dx) * stride_f;
                let cy = ((row as f32) + dy) * stride_f;
                let bw = dw.exp() * stride_f;
                let bh = dh.exp() * stride_f;

                let x1 = ((cx - bw * 0.5) * scale_x).clamp(0.0, max_x);
                let y1 = ((cy - bh * 0.5) * scale_y).clamp(0.0, max_y);
                let x2 = ((cx + bw * 0.5) * scale_x).clamp(0.0, max_x);
                let y2 = ((cy + bh * 0.5) * scale_y).clamp(0.0, max_y);
                let width = x2 - x1;
                let height = y2 - y1;
                if width <= 1.0 || height <= 1.0 {
                    continue;
                }

                let k = idx * 10;
                let lm = |pair: usize| -> [f32; 2] {
                    let lx = (((col as f32) + sanitize_finite(level.kps[k + pair * 2]))
                        * stride_f
                        * scale_x)
                        .clamp(0.0, max_x);
                    let ly = (((row as f32) + sanitize_finite(level.kps[k + pair * 2 + 1]))
                        * stride_f
                        * scale_y)
                        .clamp(0.0, max_y);
                    [lx, ly]
                };

                candidates.push(YtFaceBox {
                    x: x1,
                    y: y1,
                    width,
                    height,
                    confidence: score,
                    landmarks: YtFaceLandmarks {
                        right_eye: lm(0),
                        left_eye: lm(1),
                        nose: lm(2),
                        right_mouth: lm(3),
                        left_mouth: lm(4),
                    },
                });
            }
        }
    }

    Ok(apply_iou_nms(candidates, iou_threshold))
}

fn sanitize_unit(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn sanitize_finite(v: f32) -> f32 {
    if v.is_finite() { v } else { 0.0 }
}

fn apply_iou_nms(mut boxes: Vec<YtFaceBox>, iou_threshold: f32) -> Vec<YtFaceBox> {
    boxes.sort_by(|a, b| b.confidence.total_cmp(&a.confidence));
    let mut kept: Vec<YtFaceBox> = Vec::with_capacity(boxes.len().min(16));

    for candidate in boxes {
        let suppressed = kept
            .iter()
            .any(|existing| compute_iou(existing, &candidate) > iou_threshold);
        if !suppressed {
            kept.push(candidate);
        }
    }

    kept
}

fn compute_iou(a: &YtFaceBox, b: &YtFaceBox) -> f32 {
    let x1 = a.x.max(b.x);
    let y1 = a.y.max(b.y);
    let x2 = (a.x + a.width).min(b.x + b.width);
    let y2 = (a.y + a.height).min(b.y + b.height);
    let inter = (x2 - x1).max(0.0) * (y2 - y1).max(0.0);
    if inter <= 0.0 {
        return 0.0;
    }
    let area_a = a.width.max(0.0) * a.height.max(0.0);
    let area_b = b.width.max(0.0) * b.height.max(0.0);
    let union = area_a + area_b - inter;
    if union <= f32::EPSILON {
        0.0
    } else {
        inter / union
    }
}

/// Computes a `[0.0, 1.0]` thumbnail face-framing score rewarding clear, prominent,
/// well-positioned faces over tiny background faces or empty frames.
pub fn compute_face_framing_score(faces: &[YtFaceBox], frame_width: u32, frame_height: u32) -> f32 {
    if faces.is_empty() || frame_width == 0 || frame_height == 0 {
        return 0.0;
    }

    let fw = frame_width as f32;
    let fh = frame_height as f32;
    let frame_area = fw * fh;

    let mut best = 0.0_f32;
    for face in faces {
        let area_ratio = ((face.width * face.height) / frame_area).clamp(0.0, 1.0);
        // Ideal YouTube thumbnail face occupies ~4%..35% of the frame.
        let size_score = if area_ratio < 0.005 {
            area_ratio / 0.005 * 0.25
        } else if area_ratio < 0.04 {
            0.25 + ((area_ratio - 0.005) / 0.035) * 0.75
        } else if area_ratio <= 0.35 {
            1.0
        } else {
            (1.0 - ((area_ratio - 0.35) / 0.65) * 0.45).clamp(0.55, 1.0)
        };

        // Reward faces centered horizontally (or rule-of-thirds) and in upper-middle vertical band.
        let cx_norm = ((face.x + face.width * 0.5) / fw).clamp(0.0, 1.0);
        let cy_norm = ((face.y + face.height * 0.5) / fh).clamp(0.0, 1.0);
        let horiz_dist = (cx_norm - 0.5).abs();
        let vert_dist = (cy_norm - 0.38).abs();
        let position_score = (1.0 - (horiz_dist * 0.9 + vert_dist * 1.1)).clamp(0.2, 1.0);

        // Penalize faces clipped against frame edges.
        let margin_x = fw * 0.02;
        let margin_y = fh * 0.02;
        let clipped = face.x < margin_x
            || face.y < margin_y
            || (face.x + face.width) > (fw - margin_x)
            || (face.y + face.height) > (fh - margin_y);
        let clip_factor = if clipped { 0.85 } else { 1.0 };

        let score =
            (0.45 * face.confidence.clamp(0.0, 1.0) + 0.35 * size_score + 0.20 * position_score)
                * clip_factor;
        if score > best {
            best = score;
        }
    }

    best.clamp(0.0, 1.0)
}
