use crate::features::upscale::dto::UpscaleTileProgress;
use crate::model::error::AppError;
use image::RgbImage;
use rayon::prelude::*;
use tokio_util::sync::CancellationToken;

/// Spatial coordinates of a single tile in input pixel space.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TileSpec {
    pub index: usize,
    pub row: u32,
    pub col: u32,
    pub core_x: u32,
    pub core_y: u32,
    pub core_w: u32,
    pub core_h: u32,
    pub in_x: u32,
    pub in_y: u32,
    pub in_w: u32,
    pub in_h: u32,
    pub touches_left: bool,
    pub touches_right: bool,
    pub touches_top: bool,
    pub touches_bottom: bool,
}

/// Complete tile grid plan covering a source image at a given scale and overlap padding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TilePlan {
    pub source_width: u32,
    pub source_height: u32,
    pub output_width: u32,
    pub output_height: u32,
    pub scale: u32,
    pub tile_size: u32,
    pub tile_pad: u32,
    pub discard_pad: u32,
    pub rows: u32,
    pub cols: u32,
    pub tiles: Vec<TileSpec>,
}

/// Computes a row-major tile grid plan covering `(width, height)` with clamped overlap padding.
pub fn compute_tile_plan(
    width: u32,
    height: u32,
    tile_size: u32,
    tile_pad: u32,
    scale: u32,
) -> Result<TilePlan, AppError> {
    if width == 0 || height == 0 {
        return Err(AppError::ErrImageDecode(
            "Cannot plan tiles for a zero-sized image".to_string(),
        ));
    }
    if tile_size == 0 || scale == 0 {
        return Err(AppError::ErrValidation(
            "tile_size and scale must be strictly positive".to_string(),
        ));
    }
    if tile_pad >= tile_size / 2 && (width > tile_size || height > tile_size) {
        return Err(AppError::ErrValidation(format!(
            "tile_pad ({tile_pad}) must be strictly less than half of tile_size ({tile_size})"
        )));
    }

    let output_width = width
        .checked_mul(scale)
        .ok_or_else(|| AppError::ErrValidation("Upscaled output width overflowed".to_string()))?;
    let output_height = height
        .checked_mul(scale)
        .ok_or_else(|| AppError::ErrValidation("Upscaled output height overflowed".to_string()))?;

    let cols = width.div_ceil(tile_size);
    let rows = height.div_ceil(tile_size);
    let discard_pad = tile_pad / 2;

    let mut tiles = Vec::with_capacity((rows as usize).saturating_mul(cols as usize));
    for row in 0..rows {
        let core_y = row.saturating_mul(tile_size);
        let core_h = tile_size.min(height.saturating_sub(core_y));
        let in_y = core_y.saturating_sub(tile_pad);
        let in_y_end = core_y
            .saturating_add(core_h)
            .saturating_add(tile_pad)
            .min(height);
        let in_h = in_y_end.saturating_sub(in_y);
        let touches_top = in_y == 0;
        let touches_bottom = in_y_end == height;

        for col in 0..cols {
            let core_x = col.saturating_mul(tile_size);
            let core_w = tile_size.min(width.saturating_sub(core_x));
            let in_x = core_x.saturating_sub(tile_pad);
            let in_x_end = core_x
                .saturating_add(core_w)
                .saturating_add(tile_pad)
                .min(width);
            let in_w = in_x_end.saturating_sub(in_x);
            let touches_left = in_x == 0;
            let touches_right = in_x_end == width;

            tiles.push(TileSpec {
                index: tiles.len(),
                row,
                col,
                core_x,
                core_y,
                core_w,
                core_h,
                in_x,
                in_y,
                in_w,
                in_h,
                touches_left,
                touches_right,
                touches_top,
                touches_bottom,
            });
        }
    }

    Ok(TilePlan {
        source_width: width,
        source_height: height,
        output_width,
        output_height,
        scale,
        tile_size,
        tile_pad,
        discard_pad,
        rows,
        cols,
        tiles,
    })
}

/// Sliding row-band `f32` weighted RGB accumulator that blends overlapping upscaled tiles
/// and flushes finalized output rows straight into `RgbImage` (`u8`) to bound peak RAM.
pub struct TileBlendAccumulator {
    output_width: u32,
    output_height: u32,
    scale: u32,
    discard_out: u32,
    ramp_out: u32,
    band_start_y: u32,
    band_rows: u32,
    band_rgba: Vec<[f32; 4]>,
    output: RgbImage,
}

impl TileBlendAccumulator {
    /// Allocates the output image and a single-row-band `f32` accumulation strip.
    pub fn new(plan: &TilePlan) -> Result<Self, AppError> {
        let max_tile_in_h = plan
            .tile_size
            .saturating_add(plan.tile_pad.saturating_mul(2));
        let band_rows = max_tile_in_h
            .saturating_mul(plan.scale)
            .min(plan.output_height)
            .max(1);
        let band_len = (plan.output_width as usize)
            .checked_mul(band_rows as usize)
            .ok_or_else(|| {
                AppError::ErrValidation("Tile blend accumulator buffer overflowed".to_string())
            })?;

        let out_bytes = (plan.output_width as usize)
            .checked_mul(plan.output_height as usize)
            .and_then(|px| px.checked_mul(3))
            .ok_or_else(|| {
                AppError::ErrValidation("Upscaled output image buffer overflowed".to_string())
            })?;
        let output =
            RgbImage::from_raw(plan.output_width, plan.output_height, vec![0_u8; out_bytes])
                .ok_or_else(|| {
                    AppError::ErrValidation("Failed to allocate upscaled output image".to_string())
                })?;

        let keep_pad = plan.tile_pad.saturating_sub(plan.discard_pad);
        let discard_out = plan.discard_pad.saturating_mul(plan.scale);
        let ramp_out = keep_pad.saturating_mul(2).saturating_mul(plan.scale);

        Ok(Self {
            output_width: plan.output_width,
            output_height: plan.output_height,
            scale: plan.scale,
            discard_out,
            ramp_out,
            band_start_y: 0,
            band_rows,
            band_rgba: vec![[0.0_f32; 4]; band_len],
            output,
        })
    }

    /// Blends one upscaled tile into the active row-band buffer, discarding interior border
    /// padding and applying separable linear feather weights across overlap zones.
    pub fn accumulate_tile(
        &mut self,
        tile: &TileSpec,
        upscaled_tile: &RgbImage,
    ) -> Result<(), AppError> {
        let expected_w = tile.in_w.saturating_mul(self.scale);
        let expected_h = tile.in_h.saturating_mul(self.scale);
        if upscaled_tile.dimensions() != (expected_w, expected_h) {
            return Err(AppError::ErrImageDecode(format!(
                "Upscaled tile {} dimensions {:?} do not match expected {}x{}",
                tile.index,
                upscaled_tile.dimensions(),
                expected_w,
                expected_h
            )));
        }

        let keep_x0 = if tile.touches_left {
            0
        } else {
            self.discard_out.min(expected_w)
        };
        let keep_x1 = if tile.touches_right {
            expected_w
        } else {
            expected_w.saturating_sub(self.discard_out)
        };
        let keep_y0 = if tile.touches_top {
            0
        } else {
            self.discard_out.min(expected_h)
        };
        let keep_y1 = if tile.touches_bottom {
            expected_h
        } else {
            expected_h.saturating_sub(self.discard_out)
        };

        if keep_x0 >= keep_x1 || keep_y0 >= keep_y1 {
            return Ok(());
        }

        let tile_out_x0 = tile.in_x.saturating_mul(self.scale);
        let tile_out_y0 = tile.in_y.saturating_mul(self.scale);
        let out_w = self.output_width as usize;
        let first_global_y = tile_out_y0.saturating_add(keep_y0);
        let last_global_y = tile_out_y0.saturating_add(keep_y1 - 1);
        if first_global_y < self.band_start_y
            || last_global_y >= self.band_start_y.saturating_add(self.band_rows)
        {
            return Err(AppError::ErrValidation(format!(
                "Tile {} output rows [{first_global_y}..={last_global_y}] fell outside active blend band [{}..{})",
                tile.index,
                self.band_start_y,
                self.band_start_y + self.band_rows
            )));
        }

        let wx_table: Vec<f32> = (keep_x0..keep_x1)
            .map(|lx| {
                axis_weight(
                    lx,
                    keep_x0,
                    keep_x1,
                    self.ramp_out,
                    !tile.touches_left,
                    !tile.touches_right,
                )
            })
            .collect();

        let band_start_row = (first_global_y - self.band_start_y) as usize;
        let row_count = (keep_y1 - keep_y0) as usize;
        let tile_w = expected_w as usize;
        let tile_raw = upscaled_tile.as_raw();
        let ramp_out = self.ramp_out;
        let touches_top = tile.touches_top;
        let touches_bottom = tile.touches_bottom;
        let start_x = tile_out_x0.saturating_add(keep_x0) as usize;
        let keep_x0_usize = keep_x0 as usize;
        let band_slice =
            &mut self.band_rgba[band_start_row * out_w..(band_start_row + row_count) * out_w];

        band_slice
            .par_chunks_exact_mut(out_w)
            .enumerate()
            .for_each(|(row_idx, band_row)| {
                let ly = keep_y0 + row_idx as u32;
                let wy = axis_weight(
                    ly,
                    keep_y0,
                    keep_y1,
                    ramp_out,
                    !touches_top,
                    !touches_bottom,
                );
                let src_row = &tile_raw[(ly as usize) * tile_w * 3..(ly as usize + 1) * tile_w * 3];
                let dst_span = &mut band_row[start_x..start_x + wx_table.len()];

                for (offset_x, (&wx, acc)) in wx_table.iter().zip(dst_span.iter_mut()).enumerate() {
                    let weight = wx * wy;
                    let px_base = (keep_x0_usize + offset_x) * 3;
                    acc[0] += f32::from(src_row[px_base]) * weight;
                    acc[1] += f32::from(src_row[px_base + 1]) * weight;
                    acc[2] += f32::from(src_row[px_base + 2]) * weight;
                    acc[3] += weight;
                }
            });

        Ok(())
    }

    /// Flushes all finalized output rows strictly below `next_row_min_out_y` into `RgbImage`
    /// and slides the `f32` accumulation window forward.
    pub fn flush_rows_before(&mut self, next_row_min_out_y: u32) {
        let flush_until = next_row_min_out_y
            .min(self.output_height)
            .min(self.band_start_y.saturating_add(self.band_rows));
        if flush_until <= self.band_start_y {
            return;
        }

        let flush_count = (flush_until - self.band_start_y) as usize;
        let out_w = self.output_width as usize;
        let start_byte = (self.band_start_y as usize) * out_w * 3;
        let end_byte = start_byte + flush_count * out_w * 3;
        let dst_slice = &mut self.output.as_mut()[start_byte..end_byte];
        let band_slice = &self.band_rgba[..flush_count * out_w];

        dst_slice
            .par_chunks_exact_mut(out_w * 3)
            .zip(band_slice.par_chunks_exact(out_w))
            .for_each(|(dst_row, band_row)| {
                for (x, acc) in band_row.iter().enumerate() {
                    let inv_w = if acc[3] > 0.0 { 1.0_f32 / acc[3] } else { 0.0 };
                    let base = x * 3;
                    dst_row[base] = (acc[0] * inv_w).round().clamp(0.0, 255.0) as u8;
                    dst_row[base + 1] = (acc[1] * inv_w).round().clamp(0.0, 255.0) as u8;
                    dst_row[base + 2] = (acc[2] * inv_w).round().clamp(0.0, 255.0) as u8;
                }
            });

        let remaining_rows = (self.band_rows as usize).saturating_sub(flush_count);
        if remaining_rows > 0 {
            self.band_rgba.copy_within(flush_count * out_w.., 0);
        }
        self.band_rgba[remaining_rows * out_w..].fill([0.0_f32; 4]);
        self.band_start_y = flush_until;
    }

    /// Flushes all remaining rows and returns the finalized upscaled `RgbImage`.
    pub fn finish(mut self) -> Result<RgbImage, AppError> {
        self.flush_rows_before(self.output_height);
        Ok(self.output)
    }
}

/// Executes tiled super-resolution across `source`, cropping each tile, invoking `infer_tile`,
/// blending overlaps seamlessly, and returning `(upscaled_rgb, tile_count)`.
pub fn run_tiled_upscale<E, F>(
    source: &RgbImage,
    tile_size: u32,
    tile_pad: u32,
    scale: u32,
    infer_tile: F,
) -> Result<(RgbImage, usize), E>
where
    E: From<AppError>,
    F: FnMut(&TileSpec, &RgbImage) -> Result<RgbImage, E>,
{
    let token = CancellationToken::new();
    run_tiled_upscale_controlled(
        source,
        tile_size,
        tile_pad,
        scale,
        &token,
        |_| {},
        infer_tile,
    )
}

/// Executes tiled super-resolution with cooperative per-tile cancellation (`CancellationToken`)
/// and monotonic per-tile progress callbacks (`Tile 1/Y .. Tile Y/Y`).
pub fn run_tiled_upscale_controlled<E, F, P>(
    source: &RgbImage,
    tile_size: u32,
    tile_pad: u32,
    scale: u32,
    cancel_token: &CancellationToken,
    mut on_progress: P,
    mut infer_tile: F,
) -> Result<(RgbImage, usize), E>
where
    E: From<AppError>,
    F: FnMut(&TileSpec, &RgbImage) -> Result<RgbImage, E>,
    P: FnMut(UpscaleTileProgress),
{
    if cancel_token.is_cancelled() {
        return Err(AppError::ErrCancelled.into());
    }

    let plan = compute_tile_plan(source.width(), source.height(), tile_size, tile_pad, scale)?;
    let tile_count = plan.tiles.len();

    // Fast path: single tile covering the full image needs no cropping or overlap blending.
    if tile_count == 1 {
        let tile_spec = plan.tiles[0];
        let upscaled = infer_tile(&tile_spec, source)?;
        if cancel_token.is_cancelled() {
            return Err(AppError::ErrCancelled.into());
        }
        if upscaled.dimensions() != (plan.output_width, plan.output_height) {
            return Err(AppError::ErrImageDecode(format!(
                "Single-tile upscale dimensions {:?} do not match expected {}x{}",
                upscaled.dimensions(),
                plan.output_width,
                plan.output_height
            ))
            .into());
        }
        on_progress(UpscaleTileProgress {
            tile_index: 1,
            tile_total: 1,
            tile_size: plan.tile_size,
        });
        return Ok((upscaled, 1));
    }

    let mut accumulator = TileBlendAccumulator::new(&plan)?;
    let cols = plan.cols as usize;
    let mut completed_tiles: usize = 0;

    for row in 0..plan.rows as usize {
        let row_start = row * cols;
        let row_end = row_start + cols;
        for tile_spec in &plan.tiles[row_start..row_end] {
            if cancel_token.is_cancelled() {
                return Err(AppError::ErrCancelled.into());
            }
            let crop = crop_rgb_tile(source, tile_spec);
            let upscaled_tile = infer_tile(tile_spec, &crop)?;
            if cancel_token.is_cancelled() {
                return Err(AppError::ErrCancelled.into());
            }
            accumulator.accumulate_tile(tile_spec, &upscaled_tile)?;
            completed_tiles += 1;
            on_progress(UpscaleTileProgress {
                tile_index: completed_tiles,
                tile_total: tile_count,
                tile_size: plan.tile_size,
            });
        }

        if let Some(next_row_first) = plan.tiles.get(row_end) {
            let next_keep_in_y = if next_row_first.touches_top {
                next_row_first.in_y
            } else {
                next_row_first.in_y.saturating_add(plan.discard_pad)
            };
            accumulator.flush_rows_before(next_keep_in_y.saturating_mul(plan.scale));
        }
    }

    let output = accumulator.finish()?;
    Ok((output, tile_count))
}

fn crop_rgb_tile(source: &RgbImage, tile: &TileSpec) -> RgbImage {
    let src_w = source.width() as usize;
    let src_raw = source.as_raw();
    let dst_w = tile.in_w as usize;
    let dst_h = tile.in_h as usize;
    let mut raw = vec![0_u8; dst_w * dst_h * 3];

    for dy in 0..dst_h {
        let sy = (tile.in_y as usize) + dy;
        let src_start = (sy * src_w + (tile.in_x as usize)) * 3;
        let dst_start = dy * dst_w * 3;
        raw[dst_start..dst_start + dst_w * 3]
            .copy_from_slice(&src_raw[src_start..src_start + dst_w * 3]);
    }

    RgbImage::from_raw(tile.in_w, tile.in_h, raw)
        .unwrap_or_else(|| RgbImage::new(tile.in_w, tile.in_h))
}

#[inline]
fn axis_weight(
    pos: u32,
    keep_start: u32,
    keep_end: u32,
    ramp_len: u32,
    has_left_seam: bool,
    has_right_seam: bool,
) -> f32 {
    if ramp_len == 0 {
        return 1.0;
    }

    let denom = (ramp_len + 1) as f32;
    let mut w = 1.0_f32;

    if has_left_seam {
        let dist_left = pos.saturating_sub(keep_start);
        if dist_left < ramp_len {
            w = w.min((dist_left + 1) as f32 / denom);
        }
    }

    if has_right_seam {
        let dist_right = keep_end.saturating_sub(pos);
        if dist_right <= ramp_len {
            w = w.min(dist_right as f32 / denom);
        }
    }

    w
}
