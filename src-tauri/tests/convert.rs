use image::codecs::gif::GifEncoder;
use image::{
    ColorType, DynamicImage, Frame, ImageBuffer, ImageFormat, Rgb, RgbImage, Rgba, RgbaImage,
};
use museum_image_generator_lib::features::convert::codecs::render_square_padded_rgba;
use museum_image_generator_lib::features::convert::dto::{
    ConvertBatchResult, ConvertFormat, ConvertOptions, ConvertWarning, RgbColor,
};
use museum_image_generator_lib::features::convert::service::{
    convert_image, convert_to_memory, run_convert_job,
};
use museum_image_generator_lib::model::job::{JobKind, JobPayload, JobProgressEvent, JobStatus};
use museum_image_generator_lib::model::settings::{ConflictPolicy, OutputConfig};
use museum_image_generator_lib::services::job_queue::{JobQueue, ProgressEmitter};
use serde_json::{Map, Value};
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use uuid::Uuid;

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(prefix: &str) -> Self {
        let path = std::env::temp_dir().join(format!("mig-convert-{prefix}-{}", Uuid::new_v4()));
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[derive(Default)]
struct RecordingEmitter {
    events: Mutex<Vec<JobProgressEvent>>,
}

impl RecordingEmitter {
    fn snapshot(&self) -> Vec<JobProgressEvent> {
        self.events.lock().expect("emitter lock").clone()
    }
}

impl ProgressEmitter for RecordingEmitter {
    fn emit_progress(&self, event: JobProgressEvent) {
        self.events.lock().expect("emitter lock").push(event);
    }
}

async fn wait_for_terminal(queue: &JobQueue, job_id: &str, timeout: Duration) -> JobStatus {
    let start = Instant::now();
    loop {
        if let Some(summary) = queue.list_jobs().into_iter().find(|j| j.job_id == job_id)
            && summary.status.is_terminal()
        {
            return summary.status;
        }
        assert!(
            start.elapsed() < timeout,
            "timed out waiting for job {job_id} to finish"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

fn build_rgb_pattern(width: u32, height: u32) -> RgbImage {
    RgbImage::from_fn(width, height, |x, y| {
        let r = if x < width / 2 { 220 } else { 40 };
        let g = if y < height / 2 { 190 } else { 60 };
        let b = ((x + y) % 200) as u8;
        Rgb([r, g, b])
    })
}

fn build_rgba_with_transparent_band(width: u32, height: u32) -> RgbaImage {
    RgbaImage::from_fn(width, height, |x, y| {
        if y < height / 3 {
            // Fully transparent top third
            Rgba([0, 0, 0, 0])
        } else if y < (2 * height) / 3 {
            // Semi-transparent middle third (pure red at ~50% alpha)
            Rgba([255, 0, 0, 128])
        } else {
            // Opaque bottom third (blue-ish)
            Rgba([20, 40, ((x * 3) % 255) as u8, 255])
        }
    })
}

/// Writes a valid uncompressed 8-bit classic little-endian CMYK TIFF (`PhotometricInterpretation=5`)
/// with 4 distinct horizontal bands: White, Cyan, Magenta, Black.
fn write_cmyk_tiff(path: &Path) {
    let width: u32 = 16;
    let height: u32 = 16;
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);

    for y in 0..height {
        let cmyk: [u8; 4] = if y < 4 {
            [0, 0, 0, 0] // White -> RGB (255, 255, 255)
        } else if y < 8 {
            [255, 0, 0, 0] // Cyan -> RGB (0, 255, 255)
        } else if y < 12 {
            [0, 255, 0, 0] // Magenta -> RGB (255, 0, 255)
        } else {
            [0, 0, 0, 255] // Black -> RGB (0, 0, 0)
        };
        for _ in 0..width {
            pixels.extend_from_slice(&cmyk);
        }
    }

    let bytes = build_classic_tiff_bytes(&[TiffPageSpec {
        width,
        height,
        bits_per_sample: [8, 8, 8, 8],
        samples_per_pixel: 4,
        photometric: 5, // Separated (CMYK)
        pixels: &pixels,
    }]);

    fs::write(path, bytes).expect("write cmyk tiff");
}

struct TiffPageSpec<'a> {
    width: u32,
    height: u32,
    bits_per_sample: [u16; 4],
    samples_per_pixel: u16,
    photometric: u16,
    pixels: &'a [u8],
}

fn build_classic_tiff_bytes(pages: &[TiffPageSpec<'_>]) -> Vec<u8> {
    let mut out = Vec::new();
    // Little-endian classic TIFF header: "II", magic 42, IFD0 offset (patched below)
    out.extend_from_slice(b"II");
    out.extend_from_slice(&42u16.to_le_bytes());
    let first_ifd_patch_pos = out.len();
    out.extend_from_slice(&0u32.to_le_bytes());

    let mut prev_next_ifd_patch = first_ifd_patch_pos;

    for page in pages {
        // Place BitsPerSample array (for 4-channel) and Strip data before the IFD
        let bps_offset = out.len() as u32;
        for sample in &page.bits_per_sample[..usize::from(page.samples_per_pixel)] {
            out.extend_from_slice(&sample.to_le_bytes());
        }

        let strip_offset = out.len() as u32;
        out.extend_from_slice(page.pixels);

        let ifd_offset = out.len() as u32;
        out[prev_next_ifd_patch..prev_next_ifd_patch + 4]
            .copy_from_slice(&ifd_offset.to_le_bytes());

        // 9 standard baseline IFD entries sorted by ascending tag ID
        let entry_count: u16 = 9;
        out.extend_from_slice(&entry_count.to_le_bytes());

        let write_entry = |buf: &mut Vec<u8>, tag: u16, ty: u16, count: u32, value: u32| {
            buf.extend_from_slice(&tag.to_le_bytes());
            buf.extend_from_slice(&ty.to_le_bytes());
            buf.extend_from_slice(&count.to_le_bytes());
            buf.extend_from_slice(&value.to_le_bytes());
        };

        // 256: ImageWidth (LONG)
        write_entry(&mut out, 256, 4, 1, page.width);
        // 257: ImageLength (LONG)
        write_entry(&mut out, 257, 4, 1, page.height);
        // 258: BitsPerSample (SHORT)
        let bps_value = if page.samples_per_pixel <= 2 {
            u32::from(page.bits_per_sample[0]) | (u32::from(page.bits_per_sample[1]) << 16)
        } else {
            bps_offset
        };
        write_entry(
            &mut out,
            258,
            3,
            u32::from(page.samples_per_pixel),
            bps_value,
        );
        // 259: Compression = 1 (None)
        write_entry(&mut out, 259, 3, 1, 1);
        // 262: PhotometricInterpretation
        write_entry(&mut out, 262, 3, 1, u32::from(page.photometric));
        // 273: StripOffsets (LONG)
        write_entry(&mut out, 273, 4, 1, strip_offset);
        // 277: SamplesPerPixel (SHORT)
        write_entry(&mut out, 277, 3, 1, u32::from(page.samples_per_pixel));
        // 278: RowsPerStrip (LONG)
        write_entry(&mut out, 278, 4, 1, page.height);
        // 279: StripByteCounts (LONG)
        write_entry(&mut out, 279, 4, 1, page.pixels.len() as u32);

        prev_next_ifd_patch = out.len();
        out.extend_from_slice(&0u32.to_le_bytes());
    }

    out
}

/// Writes an Adobe-style CMYK JPEG (`JCS_CMYK` + APP14 Adobe marker transform=0) where
/// pixel channels are inverted (`255 - C, 255 - M, 255 - Y, 255 - K`) per Adobe JPEG convention.
fn write_adobe_cmyk_jpeg(path: &Path) {
    let width = 16usize;
    let height = 16usize;
    let mut raw = Vec::with_capacity(width * height * 4);

    for y in 0..height {
        // Logical CMYK: White (0,0,0,0) on top half, Cyan (255,0,0,0) on bottom half
        // Adobe JPEG convention stores inverted CMYK bytes: (255-C, 255-M, 255-Y, 255-K)
        let adobe_cmyk: [u8; 4] = if y < height / 2 {
            [255, 255, 255, 255] // White
        } else {
            [0, 255, 255, 255] // Cyan
        };
        for _ in 0..width {
            raw.extend_from_slice(&adobe_cmyk);
        }
    }

    let mut comp = mozjpeg::Compress::new(mozjpeg::ColorSpace::JCS_CMYK);
    comp.set_size(width, height);
    comp.set_quality(98.0);
    let mut started = comp.start_compress(Vec::new()).expect("start cmyk jpeg");
    // APP14 Adobe marker: "Adobe" (5) + version (2) + flags0 (2) + flags1 (2) + transform=0 (1)
    let adobe_app14: [u8; 12] = [b'A', b'd', b'o', b'b', b'e', 0, 100, 0, 0, 0, 0, 0];
    started.write_marker(mozjpeg::Marker::APP(14), &adobe_app14);
    started.write_scanlines(&raw).expect("write cmyk scanlines");
    let bytes = started.finish().expect("finish cmyk jpeg");
    fs::write(path, bytes).expect("save cmyk jpeg");
}

#[test]
fn convert_options_validation_rejects_invalid_inputs_and_normalizes_ico_sizes() {
    let valid = ConvertOptions {
        format: ConvertFormat::Ico,
        ico_sizes: vec![256, 16, 48, 16, 32],
        ..Default::default()
    };
    assert!(valid.validate().is_ok());
    assert_eq!(valid.normalized_ico_sizes(), vec![16, 32, 48, 256]);

    let bad_q_low = ConvertOptions {
        quality: 0,
        ..Default::default()
    };
    assert_eq!(
        bad_q_low.validate().expect_err("q=0 invalid").code(),
        "ErrValidation"
    );

    let bad_q_high = ConvertOptions {
        quality: 101,
        ..Default::default()
    };
    assert_eq!(
        bad_q_high.validate().expect_err("q=101 invalid").code(),
        "ErrValidation"
    );

    let empty_ico = ConvertOptions {
        ico_sizes: vec![],
        ..Default::default()
    };
    assert_eq!(
        empty_ico.validate().expect_err("empty ico invalid").code(),
        "ErrValidation"
    );

    let bad_ico_size = ConvertOptions {
        ico_sizes: vec![16, 24, 32],
        ..Default::default()
    };
    assert_eq!(
        bad_ico_size
            .validate()
            .expect_err("24px ico invalid")
            .code(),
        "ErrValidation"
    );

    let bad_avif_speed = ConvertOptions {
        avif_speed: Some(11),
        ..Default::default()
    };
    assert_eq!(
        bad_avif_speed
            .validate()
            .expect_err("avif speed=11 invalid")
            .code(),
        "ErrValidation"
    );

    let bad_png_level = ConvertOptions {
        png_optimization_level: Some(7),
        ..Default::default()
    };
    assert_eq!(
        bad_png_level
            .validate()
            .expect_err("png level=7 invalid")
            .code(),
        "ErrValidation"
    );

    let bad_suffix = ConvertOptions {
        suffix_pattern: Some("../escape".to_string()),
        ..Default::default()
    };
    assert_eq!(
        bad_suffix
            .validate()
            .expect_err("traversal suffix invalid")
            .code(),
        "ErrValidation"
    );
}

#[test]
fn format_matrix_converts_all_decodable_inputs_to_all_eight_output_formats() {
    let dir = TempDirGuard::new("matrix");

    // Seed all 7 currently decodable input formats (PNG, JPEG, WebP, BMP, TIFF, ICO, GIF)
    let rgb = build_rgb_pattern(32, 32);
    let rgba = build_rgba_with_transparent_band(32, 32);

    let input_specs: Vec<(&str, PathBuf)> = vec![
        ("png", {
            let p = dir.path().join("in.png");
            rgba.save_with_format(&p, ImageFormat::Png)
                .expect("save png");
            p
        }),
        ("jpeg", {
            let p = dir.path().join("in.jpg");
            rgb.save_with_format(&p, ImageFormat::Jpeg)
                .expect("save jpg");
            p
        }),
        ("webp", {
            let p = dir.path().join("in.webp");
            rgba.save_with_format(&p, ImageFormat::WebP)
                .expect("save webp");
            p
        }),
        ("bmp", {
            let p = dir.path().join("in.bmp");
            rgb.save_with_format(&p, ImageFormat::Bmp)
                .expect("save bmp");
            p
        }),
        ("tiff", {
            let p = dir.path().join("in.tiff");
            rgba.save_with_format(&p, ImageFormat::Tiff)
                .expect("save tiff");
            p
        }),
        ("ico", {
            let p = dir.path().join("in.ico");
            rgba.save_with_format(&p, ImageFormat::Ico)
                .expect("save ico");
            p
        }),
        ("gif", {
            let p = dir.path().join("in.gif");
            rgba.save_with_format(&p, ImageFormat::Gif)
                .expect("save gif");
            p
        }),
    ];

    let all_targets = [
        ConvertFormat::Png,
        ConvertFormat::Jpeg,
        ConvertFormat::Webp,
        ConvertFormat::Avif,
        ConvertFormat::Bmp,
        ConvertFormat::Tiff,
        ConvertFormat::Ico,
        ConvertFormat::Gif,
    ];

    for (src_name, src_path) in &input_specs {
        for target in all_targets {
            let opts = ConvertOptions {
                format: target,
                quality: 80,
                avif_speed: Some(9),
                ico_sizes: vec![16, 32],
                ..Default::default()
            };
            let res = convert_to_memory(src_path, &opts)
                .unwrap_or_else(|e| panic!("convert {src_name} -> {target:?} failed: {e}"));

            assert_eq!(res.source_format, *src_name);
            assert_eq!(res.target_format, target);
            assert_eq!(res.width, 32);
            assert_eq!(res.height, 32);
            assert!(res.output_size_bytes > 0);

            if target == ConvertFormat::Avif {
                assert!(res.bytes.len() > 32);
                assert_eq!(&res.bytes[4..8], b"ftyp");
                assert!(res.bytes[8..32].windows(4).any(|w| w == b"avif"));
            } else {
                let decoded = image::load_from_memory(&res.bytes)
                    .unwrap_or_else(|e| panic!("decode {src_name} -> {target:?} output: {e}"));
                assert_eq!(decoded.width(), 32);
                assert_eq!(decoded.height(), 32);
            }
        }
    }
}

#[test]
fn avif_input_returns_typed_err_image_decode() {
    let dir = TempDirGuard::new("avif-in");
    let png_path = dir.path().join("seed.png");
    build_rgb_pattern(32, 32).save(&png_path).expect("save png");

    // Produce a real AVIF file using our own encoder
    let avif_res = convert_to_memory(
        &png_path,
        &ConvertOptions {
            format: ConvertFormat::Avif,
            avif_speed: Some(9),
            ..Default::default()
        },
    )
    .expect("encode avif");

    let avif_path = dir.path().join("sample.avif");
    fs::write(&avif_path, &avif_res.bytes).expect("write avif");

    let err = convert_to_memory(&avif_path, &ConvertOptions::for_format(ConvertFormat::Png))
        .expect_err("avif input decoding should return ErrImageDecode");
    assert_eq!(err.code(), "ErrImageDecode");
}

#[test]
fn alpha_fill_color_prevents_black_artifacts_for_jpeg_and_bmp() {
    let dir = TempDirGuard::new("alpha-fill");
    let src = dir.path().join("transparent.png");
    build_rgba_with_transparent_band(24, 24)
        .save(&src)
        .expect("save transparent png");

    let fill = RgbColor {
        r: 30,
        g: 200,
        b: 60,
    };

    // BMP is lossless so we can assert exact composited pixels
    let bmp_res = convert_to_memory(
        &src,
        &ConvertOptions {
            format: ConvertFormat::Bmp,
            alpha_fill_color: fill,
            ..Default::default()
        },
    )
    .expect("convert to bmp");
    let bmp_rgb = image::load_from_memory(&bmp_res.bytes)
        .expect("decode bmp")
        .to_rgb8();
    assert_eq!(bmp_rgb.get_pixel(12, 2).0, [30, 200, 60]);
    // Middle band: 50% red (255,0,0,128) over (30,200,60) -> ~(143, 100, 30)
    let mid = bmp_rgb.get_pixel(12, 12).0;
    assert!((i16::from(mid[0]) - 143).abs() <= 2, "mid red: {mid:?}");
    assert!((i16::from(mid[1]) - 100).abs() <= 2, "mid green: {mid:?}");
    assert!((i16::from(mid[2]) - 30).abs() <= 2, "mid blue: {mid:?}");

    // JPEG is lossy; verify top transparent band is close to green fill, nowhere near black
    let jpg_res = convert_to_memory(
        &src,
        &ConvertOptions {
            format: ConvertFormat::Jpeg,
            quality: 96,
            alpha_fill_color: fill,
            ..Default::default()
        },
    )
    .expect("convert to jpeg");
    let jpg_rgb = image::load_from_memory(&jpg_res.bytes)
        .expect("decode jpeg")
        .to_rgb8();
    let top = jpg_rgb.get_pixel(12, 2).0;
    assert!((i16::from(top[0]) - 30).abs() <= 10, "jpg top: {top:?}");
    assert!((i16::from(top[1]) - 200).abs() <= 10, "jpg top: {top:?}");
    assert!((i16::from(top[2]) - 60).abs() <= 10, "jpg top: {top:?}");
}

#[test]
fn multi_resolution_ico_embeds_all_sizes_and_pads_non_square_inputs() {
    let dir = TempDirGuard::new("ico");
    let src = dir.path().join("wide.png");
    // 200x100 opaque orange banner (2:1 aspect ratio)
    let banner = RgbImage::from_fn(200, 100, |_, _| Rgb([240, 120, 20]));
    banner.save(&src).expect("save banner");

    // Verify square padding directly on a 64x64 frame:
    // 200x100 fits into 64x32 centered vertically at y = 16..48; top/bottom bars are transparent.
    let padded = render_square_padded_rgba(&DynamicImage::ImageRgb8(banner), 64);
    assert_eq!(padded.dimensions(), (64, 64));
    assert_eq!(padded.get_pixel(32, 0).0[3], 0, "top padding transparent");
    assert_eq!(
        padded.get_pixel(32, 63).0[3],
        0,
        "bottom padding transparent"
    );
    let center = padded.get_pixel(32, 32).0;
    assert_eq!(center[3], 255, "center opaque");
    assert!(center[0] > 220 && center[1] > 100 && center[2] < 40);

    let res = convert_to_memory(
        &src,
        &ConvertOptions {
            format: ConvertFormat::Ico,
            // Pass out of order + duplicates to verify deduplication & sorting
            ico_sizes: vec![256, 16, 64, 32, 128, 48, 32],
            ..Default::default()
        },
    )
    .expect("encode multi-res ico");

    assert_eq!(res.ico_sizes, vec![16, 32, 48, 64, 128, 256]);
    // Verify Windows ICONDIR header: reserved=0, type=1, count=6
    assert!(res.bytes.len() >= 6 + 6 * 16);
    assert_eq!(&res.bytes[0..2], &[0, 0]);
    assert_eq!(&res.bytes[2..4], &[1, 0]);
    let entry_count = u16::from_le_bytes([res.bytes[4], res.bytes[5]]);
    assert_eq!(entry_count, 6);

    let mut header_dims = Vec::new();
    for i in 0..usize::from(entry_count) {
        let base = 6 + i * 16;
        let w = if res.bytes[base] == 0 {
            256u32
        } else {
            u32::from(res.bytes[base])
        };
        let h = if res.bytes[base + 1] == 0 {
            256u32
        } else {
            u32::from(res.bytes[base + 1])
        };
        assert_eq!(w, h, "each ICO frame must be square");
        header_dims.push(w);
    }
    assert_eq!(header_dims, vec![16, 32, 48, 64, 128, 256]);

    // Ensure standard decoder reads the generated multi-res ICO cleanly
    let decoded = image::load_from_memory(&res.bytes).expect("decode multi-res ico");
    assert_eq!(decoded.width(), decoded.height());
}

#[test]
fn cmyk_tiff_cmyk_jpeg_and_16bit_inputs_normalize_to_srgb_without_inversion() {
    let dir = TempDirGuard::new("srgb-norm");

    // 1. 16-bit RGBA PNG -> 8-bit sRGB PNG
    let png16_path = dir.path().join("highbit.png");
    let img16: ImageBuffer<Rgba<u16>, Vec<u16>> = ImageBuffer::from_fn(16, 16, |x, _| {
        if x < 8 {
            Rgba([65535, 0, 0, 65535]) // Pure red
        } else {
            Rgba([0, 32768, 65535, 32768]) // Semi-transparent cyan-blue
        }
    });
    DynamicImage::ImageRgba16(img16)
        .save(&png16_path)
        .expect("save 16-bit png");

    let png16_out = convert_to_memory(&png16_path, &ConvertOptions::for_format(ConvertFormat::Png))
        .expect("convert 16-bit png");
    let decoded16 = image::load_from_memory(&png16_out.bytes).expect("decode 8-bit png");
    assert_eq!(decoded16.color(), ColorType::Rgba8);
    let px_red = decoded16.to_rgba8().get_pixel(2, 8).0;
    assert_eq!(px_red, [255, 0, 0, 255]);
    let px_half = decoded16.to_rgba8().get_pixel(12, 8).0;
    assert_eq!(px_half[0], 0);
    assert!((i16::from(px_half[1]) - 128).abs() <= 1);
    assert_eq!(px_half[2], 255);
    assert!((i16::from(px_half[3]) - 128).abs() <= 1);

    // 2. CMYK TIFF -> 8-bit sRGB PNG (verify White, Cyan, Magenta, Black without inversion)
    let cmyk_tiff_path = dir.path().join("cmyk.tiff");
    write_cmyk_tiff(&cmyk_tiff_path);

    let tiff_out = convert_to_memory(
        &cmyk_tiff_path,
        &ConvertOptions::for_format(ConvertFormat::Png),
    )
    .expect("convert cmyk tiff");
    let tiff_rgb = image::load_from_memory(&tiff_out.bytes)
        .expect("decode cmyk->png")
        .to_rgb8();
    assert_eq!(tiff_rgb.get_pixel(8, 1).0, [255, 255, 255], "CMYK white");
    assert_eq!(tiff_rgb.get_pixel(8, 5).0, [0, 255, 255], "CMYK cyan");
    assert_eq!(tiff_rgb.get_pixel(8, 9).0, [255, 0, 255], "CMYK magenta");
    assert_eq!(tiff_rgb.get_pixel(8, 13).0, [0, 0, 0], "CMYK black");

    // 3. Adobe CMYK JPEG -> 8-bit sRGB PNG (verify White on top, Cyan on bottom)
    let cmyk_jpg_path = dir.path().join("cmyk.jpg");
    write_adobe_cmyk_jpeg(&cmyk_jpg_path);

    let jpg_out = convert_to_memory(
        &cmyk_jpg_path,
        &ConvertOptions::for_format(ConvertFormat::Png),
    )
    .expect("convert cmyk jpeg");
    let jpg_rgb = image::load_from_memory(&jpg_out.bytes)
        .expect("decode cmyk-jpg->png")
        .to_rgb8();
    let white_px = jpg_rgb.get_pixel(8, 2).0;
    assert!(
        white_px[0] > 240 && white_px[1] > 240 && white_px[2] > 240,
        "CMYK JPEG white inverted? got {white_px:?}"
    );
    let cyan_px = jpg_rgb.get_pixel(8, 13).0;
    assert!(
        cyan_px[0] < 20 && cyan_px[1] > 235 && cyan_px[2] > 235,
        "CMYK JPEG cyan inverted? got {cyan_px:?}"
    );
}

#[test]
fn animated_gif_and_multipage_tiff_extract_first_frame_with_warnings() {
    let dir = TempDirGuard::new("multiframe");

    // 1. Two-frame animated GIF (frame 0 = red, frame 1 = blue)
    let gif_path = dir.path().join("anim.gif");
    {
        let file = File::create(&gif_path).expect("create gif");
        let mut encoder = GifEncoder::new(file);
        let f0 = RgbaImage::from_fn(16, 16, |_, _| Rgba([240, 20, 20, 255]));
        let f1 = RgbaImage::from_fn(16, 16, |_, _| Rgba([20, 20, 240, 255]));
        encoder.encode_frame(Frame::new(f0)).expect("frame 0");
        encoder.encode_frame(Frame::new(f1)).expect("frame 1");
    }

    let gif_res = convert_to_memory(&gif_path, &ConvertOptions::for_format(ConvertFormat::Png))
        .expect("convert animated gif");
    assert!(
        gif_res
            .warnings
            .contains(&ConvertWarning::AnimatedGifFirstFrameOnly)
    );
    let gif_px = image::load_from_memory(&gif_res.bytes)
        .expect("decode gif->png")
        .to_rgb8()
        .get_pixel(8, 8)
        .0;
    assert!(
        gif_px[0] > 200 && gif_px[2] < 50,
        "expected frame 0 red, got {gif_px:?}"
    );

    // 2. Two-page classic TIFF (page 0 = green, page 1 = blue)
    let tiff_path = dir.path().join("multipage.tiff");
    let page0_pixels: Vec<u8> = [20u8, 220, 40].repeat(16 * 16);
    let page1_pixels: Vec<u8> = [20u8, 40, 220].repeat(16 * 16);
    let tiff_bytes = build_classic_tiff_bytes(&[
        TiffPageSpec {
            width: 16,
            height: 16,
            bits_per_sample: [8, 8, 8, 0],
            samples_per_pixel: 3,
            photometric: 2, // RGB
            pixels: &page0_pixels,
        },
        TiffPageSpec {
            width: 16,
            height: 16,
            bits_per_sample: [8, 8, 8, 0],
            samples_per_pixel: 3,
            photometric: 2,
            pixels: &page1_pixels,
        },
    ]);
    fs::write(&tiff_path, tiff_bytes).expect("write multipage tiff");

    let tiff_res = convert_to_memory(&tiff_path, &ConvertOptions::for_format(ConvertFormat::Png))
        .expect("convert multipage tiff");
    assert!(
        tiff_res
            .warnings
            .contains(&ConvertWarning::MultiPageTiffFirstPageOnly)
    );
    let tiff_px = image::load_from_memory(&tiff_res.bytes)
        .expect("decode tiff->png")
        .to_rgb8()
        .get_pixel(8, 8)
        .0;
    assert_eq!(tiff_px, [20, 220, 40], "expected page 0 green");
}

#[test]
fn convert_image_enforces_overwrite_protection_and_conflict_policies() {
    let dir = TempDirGuard::new("overwrite");
    let src = dir.path().join("photo.png");
    build_rgb_pattern(24, 24).save(&src).expect("save src png");
    let original_bytes = fs::read(&src).expect("read src");

    let default_cfg = OutputConfig {
        default_output_dir: None,
        filename_suffix: String::new(),
        conflict_policy: ConflictPolicy::AutoRename,
    };

    // Same format + same directory + empty suffix + AutoRename -> photo (1).png
    let auto_res = convert_image(
        &src,
        None,
        &ConvertOptions::for_format(ConvertFormat::Png),
        &default_cfg,
    )
    .expect("auto rename convert");
    assert!(!auto_res.skipped);
    assert!(
        auto_res.output_path.ends_with("photo (1).png"),
        "unexpected output path: {}",
        auto_res.output_path
    );
    assert_eq!(
        fs::read(&src).expect("source intact"),
        original_bytes,
        "source file must never be overwritten"
    );

    // Same format + same directory + empty suffix + Overwrite -> refused with ErrOutputNotWritable
    let overwrite_err = convert_image(
        &src,
        None,
        &ConvertOptions {
            format: ConvertFormat::Png,
            conflict_policy: Some(ConflictPolicy::Overwrite),
            ..Default::default()
        },
        &default_cfg,
    )
    .expect_err("must refuse overwriting original source");
    assert_eq!(overwrite_err.code(), "ErrOutputNotWritable");

    // Different target format with Skip when destination already exists
    let out_dir = dir.path().join("out");
    fs::create_dir_all(&out_dir).expect("create out");
    let existing_webp = out_dir.join("photo.webp");
    fs::write(&existing_webp, b"existing-sentinel").expect("write sentinel");

    let skip_res = convert_image(
        &src,
        Some(&out_dir),
        &ConvertOptions {
            format: ConvertFormat::Webp,
            conflict_policy: Some(ConflictPolicy::Skip),
            ..Default::default()
        },
        &default_cfg,
    )
    .expect("skip existing");
    assert!(skip_res.skipped);
    assert_eq!(
        fs::read(&existing_webp).expect("read sentinel"),
        b"existing-sentinel"
    );
}

#[tokio::test]
async fn run_convert_job_executes_batch_on_job_queue_and_emits_batch_result() {
    let dir = TempDirGuard::new("job-queue");
    let out_dir = dir.path().join("converted");

    let mut inputs = Vec::new();
    for idx in 0..3 {
        let p = dir.path().join(format!("item_{idx}.png"));
        build_rgba_with_transparent_band(32, 24)
            .save(&p)
            .expect("save input");
        inputs.push(p.to_string_lossy().into_owned());
    }

    let options_val = serde_json::to_value(ConvertOptions {
        format: ConvertFormat::Webp,
        quality: 80,
        suffix_pattern: Some(String::new()),
        ..Default::default()
    })
    .expect("serialize options");
    let options_map = match options_val {
        Value::Object(map) => map,
        _ => Map::new(),
    };

    let payload = JobPayload {
        inputs,
        output_dir: Some(out_dir.to_string_lossy().into_owned()),
        options: options_map,
    };

    let queue = JobQueue::new(2);
    let emitter = Arc::new(RecordingEmitter::default());
    let emitter_dyn: Arc<dyn ProgressEmitter> = emitter.clone();

    let handle = queue
        .enqueue_with_runner(
            JobKind::Convert,
            payload,
            emitter_dyn,
            |ctx, job_payload| run_convert_job(ctx, job_payload, OutputConfig::default()),
        )
        .expect("enqueue convert job");

    let status = wait_for_terminal(&queue, &handle.job_id, Duration::from_secs(10)).await;
    assert_eq!(status, JobStatus::Completed);

    let events = emitter.snapshot();
    let completed = events
        .iter()
        .find(|e| e.status == JobStatus::Completed)
        .expect("completed event");
    let result_map = completed
        .result
        .as_ref()
        .expect("completed event has result");
    let batch: ConvertBatchResult =
        serde_json::from_value(Value::Object(result_map.clone())).expect("parse batch result");

    assert_eq!(batch.processed_count, 3);
    assert_eq!(batch.skipped_count, 0);
    assert_eq!(batch.items.len(), 3);
    assert!(batch.total_output_bytes > 0);

    for item in &batch.items {
        assert_eq!(item.source_format, "png");
        assert_eq!(item.target_format, ConvertFormat::Webp);
        assert!(Path::new(&item.output_path).is_file());
    }
}
