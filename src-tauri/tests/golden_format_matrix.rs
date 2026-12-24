use image::{ColorType, DynamicImage, ImageBuffer, ImageDecoder, ImageReader, Rgb, Rgba};
use museum_image_generator_lib::features::convert::dto::{
    ConvertFormat, ConvertOptions, ConvertWarning, RgbColor,
};
use museum_image_generator_lib::features::convert::service::{convert_image, convert_to_memory};
use museum_image_generator_lib::model::error::AppError;
use museum_image_generator_lib::model::settings::OutputConfig;
use museum_image_generator_lib::services::image_ops::PreviewCache;
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use uuid::Uuid;

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(prefix: &str) -> Self {
        let path = std::env::temp_dir().join(format!("mig-golden-{prefix}-{}", Uuid::new_v4()));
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

fn fixtures_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
}

fn fixture_path(name: &str) -> PathBuf {
    fixtures_dir().join(name)
}

#[derive(Clone, Copy)]
enum ColorCheck {
    FourQuadrants,
    AlphaThreeBand,
    SolidRed,
}

fn assert_four_quadrants_not_inverted(img: &DynamicImage, label: &str) {
    let rgb = img.to_rgb8();
    let w = rgb.width();
    let h = rgb.height();
    let tl = rgb.get_pixel(w / 4, h / 4).0;
    let tr = rgb.get_pixel((3 * w) / 4, h / 4).0;
    let bl = rgb.get_pixel(w / 4, (3 * h) / 4).0;
    let br = rgb.get_pixel((3 * w) / 4, (3 * h) / 4).0;

    assert!(
        tl[0] > 170 && tl[1] < 90 && tl[2] < 90,
        "{label}: top-left expected red, got {tl:?}"
    );
    assert!(
        tr[1] > 160 && tr[0] < 90 && tr[2] < 100,
        "{label}: top-right expected green, got {tr:?}"
    );
    assert!(
        bl[2] > 170 && bl[0] < 90 && bl[1] < 100,
        "{label}: bottom-left expected blue, got {bl:?}"
    );
    assert!(
        br[0] > 170 && br[1] > 160 && br[2] < 100,
        "{label}: bottom-right expected yellow, got {br:?}"
    );
}

fn assert_alpha_three_band_fidelity(img: &DynamicImage, target: ConvertFormat, label: &str) {
    let rgba = img.to_rgba8();
    let w = rgba.width();
    let h = rgba.height();
    let top = rgba.get_pixel(w / 2, h / 6).0;
    let bottom = rgba.get_pixel(w / 2, (5 * h) / 6).0;

    assert!(
        bottom[2] > 160 && bottom[0] < 80 && bottom[1] < 110,
        "{label}: bottom opaque band expected blue, got {bottom:?}"
    );

    if target.supports_alpha() {
        assert!(
            top[3] < 16,
            "{label}: top band should remain transparent for {target:?}, got {top:?}"
        );
    } else {
        assert!(
            top[0] > 235 && top[1] > 235 && top[2] > 235,
            "{label}: top transparent band should flatten to white for {target:?}, got {top:?}"
        );
    }
}

fn assert_valid_ico_container(bytes: &[u8], expected_sizes: &[u32], label: &str) {
    assert!(
        bytes.len() >= 6 + expected_sizes.len() * 16,
        "{label}: ICO buffer too short ({} bytes)",
        bytes.len()
    );
    assert_eq!(&bytes[0..2], &[0, 0], "{label}: ICONDIR reserved must be 0");
    assert_eq!(&bytes[2..4], &[1, 0], "{label}: ICONDIR type must be 1");

    let count = u16::from_le_bytes([bytes[4], bytes[5]]);
    assert_eq!(
        usize::from(count),
        expected_sizes.len(),
        "{label}: ICONDIR entry count mismatch"
    );

    let mut parsed_sizes = Vec::with_capacity(usize::from(count));
    for i in 0..usize::from(count) {
        let base = 6 + i * 16;
        let w = if bytes[base] == 0 {
            256u32
        } else {
            u32::from(bytes[base])
        };
        let h = if bytes[base + 1] == 0 {
            256u32
        } else {
            u32::from(bytes[base + 1])
        };
        assert_eq!(w, h, "{label}: ICO entry {i} must be square ({w}x{h})");
        parsed_sizes.push(w);

        let bytes_in_res = u32::from_le_bytes([
            bytes[base + 8],
            bytes[base + 9],
            bytes[base + 10],
            bytes[base + 11],
        ]) as usize;
        let image_offset = u32::from_le_bytes([
            bytes[base + 12],
            bytes[base + 13],
            bytes[base + 14],
            bytes[base + 15],
        ]) as usize;

        assert!(
            image_offset + bytes_in_res <= bytes.len(),
            "{label}: ICO entry {i} payload out of bounds"
        );
        let payload = &bytes[image_offset..image_offset + bytes_in_res];
        assert!(
            payload.starts_with(b"\x89PNG\r\n\x1a\n"),
            "{label}: ICO entry {i} ({w}x{h}) should be PNG-compressed"
        );

        let frame_img = image::load_from_memory(payload)
            .unwrap_or_else(|e| panic!("{label}: failed to decode ICO frame {w}x{h}: {e}"));
        assert_eq!(
            (frame_img.width(), frame_img.height()),
            (w, h),
            "{label}: decoded ICO frame dimensions mismatch"
        );
    }

    assert_eq!(
        parsed_sizes, expected_sizes,
        "{label}: ICO directory dimensions mismatch"
    );
}

#[test]
fn golden_fixtures_exist_and_inspect_cleanly_via_preview_cache() {
    let dir = TempDirGuard::new("inspect");
    let cache = PreviewCache::with_max_dimension(dir.path().join("previews"), 128);

    let decodable_specs: [(&str, &str, u32, u32, Option<bool>); 10] = [
        ("sample_rgb.jpg", "jpeg", 32, 32, Some(false)),
        ("sample_alpha.png", "png", 32, 32, Some(true)),
        ("sample_anim.gif", "gif", 24, 24, None),
        ("sample_cmyk.jpg", "jpeg", 32, 32, Some(false)),
        ("sample_webp.webp", "webp", 32, 32, Some(true)),
        ("sample.bmp", "bmp", 32, 32, Some(false)),
        ("sample.tiff", "tiff", 32, 32, Some(true)),
        ("sample_multipage.tiff", "tiff", 24, 24, Some(false)),
        ("sample.ico", "ico", 32, 32, Some(true)),
        ("sample_exif_gps.jpg", "jpeg", 32, 32, Some(false)),
    ];

    for (name, expected_fmt, expected_w, expected_h, expected_alpha) in decodable_specs {
        let path = fixture_path(name);
        assert!(path.is_file(), "missing golden fixture: {}", path.display());
        let info = cache
            .get_image_info(&path)
            .unwrap_or_else(|e| panic!("get_image_info failed for {name}: {e}"));
        assert_eq!(info.format, expected_fmt, "format mismatch for {name}");
        assert_eq!(
            (info.width, info.height),
            (expected_w, expected_h),
            "dimensions mismatch for {name}"
        );
        if let Some(alpha) = expected_alpha {
            assert_eq!(info.has_alpha, alpha, "has_alpha mismatch for {name}");
        }
        assert!(info.size_bytes > 0, "size_bytes should be > 0 for {name}");
        assert!(
            Path::new(&info.preview_path).is_file(),
            "preview file missing for {name}"
        );
    }

    // 11th golden fixture: AVIF exists, has ISO BMFF header, and yields typed ErrImageDecode
    let avif_path = fixture_path("sample_avif.avif");
    assert!(
        avif_path.is_file(),
        "missing golden fixture: {}",
        avif_path.display()
    );
    let avif_bytes = fs::read(&avif_path).expect("read sample_avif.avif");
    assert!(avif_bytes.len() > 32);
    assert_eq!(&avif_bytes[4..8], b"ftyp");
    assert!(avif_bytes[8..32].windows(4).any(|w| w == b"avif"));

    let avif_err = cache
        .get_image_info(&avif_path)
        .expect_err("AVIF preview inspection should return ErrImageDecode");
    assert!(matches!(avif_err, AppError::ErrImageDecode(_)));
}

#[test]
fn golden_7x8_format_round_trip_matrix_56_pairs_without_color_inversion() {
    let inputs: [(&str, &str, u32, u32, ColorCheck); 7] = [
        (
            "png",
            "sample_alpha.png",
            32,
            32,
            ColorCheck::AlphaThreeBand,
        ),
        ("jpeg", "sample_rgb.jpg", 32, 32, ColorCheck::FourQuadrants),
        (
            "webp",
            "sample_webp.webp",
            32,
            32,
            ColorCheck::AlphaThreeBand,
        ),
        ("bmp", "sample.bmp", 32, 32, ColorCheck::FourQuadrants),
        ("tiff", "sample.tiff", 32, 32, ColorCheck::FourQuadrants),
        ("gif", "sample_anim.gif", 24, 24, ColorCheck::SolidRed),
        ("ico", "sample.ico", 32, 32, ColorCheck::FourQuadrants),
    ];

    let targets = [
        ConvertFormat::Png,
        ConvertFormat::Jpeg,
        ConvertFormat::Webp,
        ConvertFormat::Avif,
        ConvertFormat::Bmp,
        ConvertFormat::Tiff,
        ConvertFormat::Ico,
        ConvertFormat::Gif,
    ];

    let mut pair_count = 0usize;

    for (src_fmt, file_name, expected_w, expected_h, color_check) in inputs {
        let src_path = fixture_path(file_name);
        for target in targets {
            pair_count += 1;
            let label = format!("{file_name} ({src_fmt}) -> {target:?}");

            let opts = ConvertOptions {
                format: target,
                quality: 90,
                avif_speed: Some(9),
                ico_sizes: vec![16, 32],
                ..Default::default()
            };

            let res = convert_to_memory(&src_path, &opts)
                .unwrap_or_else(|e| panic!("{label}: conversion failed: {e}"));

            assert_eq!(res.source_format, src_fmt, "{label}: source_format");
            assert_eq!(res.target_format, target, "{label}: target_format");
            assert_eq!(res.width, expected_w, "{label}: width");
            assert_eq!(res.height, expected_h, "{label}: height");
            assert!(res.output_size_bytes > 0, "{label}: output_size_bytes");

            if src_fmt == "gif" {
                assert!(
                    res.warnings
                        .contains(&ConvertWarning::AnimatedGifFirstFrameOnly),
                    "{label}: expected AnimatedGifFirstFrameOnly warning"
                );
            }

            if target == ConvertFormat::Avif {
                assert!(res.bytes.len() > 32, "{label}: AVIF too small");
                assert_eq!(&res.bytes[4..8], b"ftyp", "{label}: missing ftyp box");
                assert!(
                    res.bytes[8..32].windows(4).any(|w| w == b"avif"),
                    "{label}: missing avif brand"
                );
                continue;
            }

            if target == ConvertFormat::Ico {
                assert_valid_ico_container(&res.bytes, &[16, 32], &label);
            }

            let decoded = image::load_from_memory(&res.bytes)
                .unwrap_or_else(|e| panic!("{label}: failed to re-decode output: {e}"));

            if target == ConvertFormat::Ico {
                assert_eq!(
                    (decoded.width(), decoded.height()),
                    (32, 32),
                    "{label}: decoded ICO largest frame dimensions"
                );
            } else {
                assert_eq!(
                    (decoded.width(), decoded.height()),
                    (expected_w, expected_h),
                    "{label}: decoded output dimensions"
                );
            }

            match color_check {
                ColorCheck::FourQuadrants => assert_four_quadrants_not_inverted(&decoded, &label),
                ColorCheck::AlphaThreeBand => {
                    assert_alpha_three_band_fidelity(&decoded, target, &label)
                }
                ColorCheck::SolidRed => {
                    let px = decoded
                        .to_rgb8()
                        .get_pixel(decoded.width() / 2, decoded.height() / 2)
                        .0;
                    assert!(
                        px[0] > 180 && px[1] < 80 && px[2] < 80,
                        "{label}: expected frame-0 red, got {px:?}"
                    );
                }
            }
        }
    }

    assert_eq!(pair_count, 56, "expected 7x8 = 56 round-trip pairs");
}

#[test]
fn golden_avif_input_returns_typed_err_image_decode() {
    let dir = TempDirGuard::new("avif-boundary");
    let avif_path = fixture_path("sample_avif.avif");
    let out_dir = dir.path().join("out");
    fs::create_dir_all(&out_dir).expect("create out dir");

    for target in [ConvertFormat::Png, ConvertFormat::Jpeg, ConvertFormat::Webp] {
        let mem_err = convert_to_memory(&avif_path, &ConvertOptions::for_format(target))
            .expect_err("AVIF input should fail in convert_to_memory");
        assert_eq!(mem_err.code(), "ErrImageDecode");

        let disk_err = convert_image(
            &avif_path,
            Some(&out_dir),
            &ConvertOptions::for_format(target),
            &OutputConfig::default(),
        )
        .expect_err("AVIF input should fail in convert_image");
        assert_eq!(disk_err.code(), "ErrImageDecode");
    }

    let remaining: Vec<_> = fs::read_dir(&out_dir)
        .expect("read out dir")
        .collect::<Result<Vec<_>, _>>()
        .expect("collect out dir entries");
    assert!(
        remaining.is_empty(),
        "failed AVIF conversions must leave zero output or .tmp files"
    );
}

#[test]
fn golden_cmyk_jpeg_and_16bit_srgb_normalization() {
    let dir = TempDirGuard::new("cmyk-16bit");

    // 1. Golden Adobe CMYK JPEG -> lossless 8-bit sRGB PNG
    let cmyk_path = fixture_path("sample_cmyk.jpg");
    let cmyk_png = convert_to_memory(&cmyk_path, &ConvertOptions::for_format(ConvertFormat::Png))
        .expect("convert sample_cmyk.jpg to png");
    let cmyk_decoded = image::load_from_memory(&cmyk_png.bytes).expect("decode cmyk->png");
    assert_eq!(cmyk_decoded.color(), ColorType::Rgb8);

    let rgb = cmyk_decoded.to_rgb8();
    let white = rgb.get_pixel(16, 4).0;
    let cyan = rgb.get_pixel(16, 12).0;
    let magenta = rgb.get_pixel(16, 20).0;
    let black = rgb.get_pixel(16, 28).0;

    assert!(
        white[0] > 235 && white[1] > 235 && white[2] > 235,
        "CMYK white inverted? got {white:?}"
    );
    assert!(
        cyan[0] < 25 && cyan[1] > 230 && cyan[2] > 230,
        "CMYK cyan inverted? got {cyan:?}"
    );
    assert!(
        magenta[0] > 230 && magenta[1] < 25 && magenta[2] > 230,
        "CMYK magenta inverted? got {magenta:?}"
    );
    assert!(
        black[0] < 25 && black[1] < 25 && black[2] < 25,
        "CMYK black inverted? got {black:?}"
    );

    // 2. 16-bit RGBA PNG -> 8-bit sRGB PNG
    let png16_path = dir.path().join("sample_16bit.png");
    let img16_rgba: ImageBuffer<Rgba<u16>, Vec<u16>> = ImageBuffer::from_fn(16, 16, |x, _| {
        if x < 8 {
            Rgba([65535, 0, 0, 65535])
        } else {
            Rgba([0, 32768, 65535, 32768])
        }
    });
    DynamicImage::ImageRgba16(img16_rgba)
        .save(&png16_path)
        .expect("save 16-bit png");

    let png16_out = convert_to_memory(&png16_path, &ConvertOptions::for_format(ConvertFormat::Png))
        .expect("convert 16-bit png");
    let decoded_png16 = image::load_from_memory(&png16_out.bytes).expect("decode 16-bit->8-bit");
    assert_eq!(decoded_png16.color(), ColorType::Rgba8);
    assert_eq!(decoded_png16.to_rgba8().get_pixel(4, 8).0, [255, 0, 0, 255]);
    let right_px = decoded_png16.to_rgba8().get_pixel(12, 8).0;
    assert_eq!(right_px[0], 0);
    assert!((i16::from(right_px[1]) - 128).abs() <= 1);
    assert_eq!(right_px[2], 255);
    assert!((i16::from(right_px[3]) - 128).abs() <= 1);

    // 3. 16-bit RGB TIFF -> 8-bit sRGB PNG
    let tiff16_path = dir.path().join("sample_16bit.tiff");
    let img16_rgb: ImageBuffer<Rgb<u16>, Vec<u16>> = ImageBuffer::from_fn(16, 16, |x, _| {
        if x < 8 {
            Rgb([0, 65535, 0])
        } else {
            Rgb([0, 0, 65535])
        }
    });
    DynamicImage::ImageRgb16(img16_rgb)
        .save(&tiff16_path)
        .expect("save 16-bit tiff");

    let tiff16_out = convert_to_memory(
        &tiff16_path,
        &ConvertOptions::for_format(ConvertFormat::Png),
    )
    .expect("convert 16-bit tiff");
    let decoded_tiff16 = image::load_from_memory(&tiff16_out.bytes).expect("decode 16-bit tiff");
    assert_eq!(decoded_tiff16.color(), ColorType::Rgb8);
    assert_eq!(decoded_tiff16.to_rgb8().get_pixel(4, 8).0, [0, 255, 0]);
    assert_eq!(decoded_tiff16.to_rgb8().get_pixel(12, 8).0, [0, 0, 255]);
}

#[test]
fn golden_alpha_to_white_flattening_for_jpeg_and_bmp() {
    let default_opts = ConvertOptions::default();
    assert_eq!(
        default_opts.alpha_fill_color,
        RgbColor {
            r: 255,
            g: 255,
            b: 255
        },
        "default alpha_fill_color must be white #FFFFFF"
    );

    for fixture_name in ["sample_alpha.png", "sample_webp.webp"] {
        let src = fixture_path(fixture_name);

        // Lossless BMP: exact pixel verification against #FFFFFF
        let bmp_res = convert_to_memory(&src, &ConvertOptions::for_format(ConvertFormat::Bmp))
            .unwrap_or_else(|e| panic!("{fixture_name} -> BMP failed: {e}"));
        let bmp_rgb = image::load_from_memory(&bmp_res.bytes)
            .expect("decode bmp")
            .to_rgb8();

        assert_eq!(
            bmp_rgb.get_pixel(16, 4).0,
            [255, 255, 255],
            "{fixture_name} -> BMP transparent band must flatten to white"
        );
        // 50% red (255, 0, 0, 128) over white (255, 255, 255) -> ~(255, 127, 127)
        let mid_bmp = bmp_rgb.get_pixel(16, 15).0;
        assert_eq!(mid_bmp[0], 255, "{fixture_name} -> BMP mid red");
        assert!(
            (i16::from(mid_bmp[1]) - 127).abs() <= 2,
            "{fixture_name} -> BMP mid green: {mid_bmp:?}"
        );
        assert!(
            (i16::from(mid_bmp[2]) - 127).abs() <= 2,
            "{fixture_name} -> BMP mid blue: {mid_bmp:?}"
        );
        assert_eq!(
            bmp_rgb.get_pixel(16, 26).0,
            [20, 60, 220],
            "{fixture_name} -> BMP opaque blue band"
        );

        // Lossy JPEG (high quality): verify white fill and zero black artifacts
        let jpg_res = convert_to_memory(
            &src,
            &ConvertOptions {
                format: ConvertFormat::Jpeg,
                quality: 96,
                ..Default::default()
            },
        )
        .unwrap_or_else(|e| panic!("{fixture_name} -> JPEG failed: {e}"));
        let jpg_rgb = image::load_from_memory(&jpg_res.bytes)
            .expect("decode jpeg")
            .to_rgb8();

        let top_jpg = jpg_rgb.get_pixel(16, 4).0;
        assert!(
            top_jpg[0] >= 245 && top_jpg[1] >= 245 && top_jpg[2] >= 245,
            "{fixture_name} -> JPEG transparent band expected white, got {top_jpg:?}"
        );
        let mid_jpg = jpg_rgb.get_pixel(16, 15).0;
        assert!(
            mid_jpg[0] >= 240
                && (i16::from(mid_jpg[1]) - 127).abs() <= 12
                && (i16::from(mid_jpg[2]) - 127).abs() <= 12,
            "{fixture_name} -> JPEG mid band expected light pink, got {mid_jpg:?}"
        );
        let bot_jpg = jpg_rgb.get_pixel(16, 26).0;
        assert!(
            bot_jpg[2] > 200 && bot_jpg[0] < 40 && bot_jpg[1] < 80,
            "{fixture_name} -> JPEG opaque blue band got {bot_jpg:?}"
        );
    }
}

#[test]
fn golden_multiframe_gif_and_multipage_tiff_emit_first_frame_warnings() {
    let gif_res = convert_to_memory(
        &fixture_path("sample_anim.gif"),
        &ConvertOptions::for_format(ConvertFormat::Png),
    )
    .expect("convert sample_anim.gif");
    assert!(
        gif_res
            .warnings
            .contains(&ConvertWarning::AnimatedGifFirstFrameOnly)
    );
    let gif_px = image::load_from_memory(&gif_res.bytes)
        .expect("decode gif->png")
        .to_rgb8()
        .get_pixel(12, 12)
        .0;
    assert!(
        gif_px[0] > 200 && gif_px[1] < 60 && gif_px[2] < 60,
        "expected animated GIF frame 0 red, got {gif_px:?}"
    );

    let tiff_res = convert_to_memory(
        &fixture_path("sample_multipage.tiff"),
        &ConvertOptions::for_format(ConvertFormat::Png),
    )
    .expect("convert sample_multipage.tiff");
    assert!(
        tiff_res
            .warnings
            .contains(&ConvertWarning::MultiPageTiffFirstPageOnly)
    );
    let tiff_px = image::load_from_memory(&tiff_res.bytes)
        .expect("decode multipage tiff->png")
        .to_rgb8()
        .get_pixel(12, 12)
        .0;
    assert_eq!(
        tiff_px,
        [20, 220, 40],
        "expected multipage TIFF page 0 green"
    );
}

#[test]
fn golden_multi_size_ico_validation() {
    // 1. Golden sample.ico itself is a valid multi-size ICO (16, 32)
    let golden_ico_bytes = fs::read(fixture_path("sample.ico")).expect("read sample.ico");
    assert_valid_ico_container(&golden_ico_bytes, &[16, 32], "golden sample.ico");

    // 2. Convert golden RGBA PNG to all 6 allowed sizes
    let all_sizes = vec![16, 32, 48, 64, 128, 256];
    let png_to_ico = convert_to_memory(
        &fixture_path("sample_alpha.png"),
        &ConvertOptions {
            format: ConvertFormat::Ico,
            ico_sizes: vec![256, 32, 128, 16, 64, 48],
            ..Default::default()
        },
    )
    .expect("convert sample_alpha.png to 6-size ico");
    assert_eq!(png_to_ico.ico_sizes, all_sizes);
    assert_valid_ico_container(
        &png_to_ico.bytes,
        &all_sizes,
        "sample_alpha.png -> 6-size ICO",
    );

    // 3. Convert golden RGB JPEG with default ICO sizes ([16, 32, 48, 256])
    let jpg_to_ico = convert_to_memory(
        &fixture_path("sample_rgb.jpg"),
        &ConvertOptions::for_format(ConvertFormat::Ico),
    )
    .expect("convert sample_rgb.jpg to default ico");
    assert_eq!(jpg_to_ico.ico_sizes, vec![16, 32, 48, 256]);
    assert_valid_ico_container(
        &jpg_to_ico.bytes,
        &[16, 32, 48, 256],
        "sample_rgb.jpg -> default ICO",
    );
}

#[test]
fn golden_exif_gps_fixture_integrity_and_strip_toggle() {
    let exif_path = fixture_path("sample_exif_gps.jpg");

    // Verify fixture actually carries readable EXIF/GPS metadata
    let mut decoder = ImageReader::open(&exif_path)
        .expect("open sample_exif_gps.jpg")
        .with_guessed_format()
        .expect("guess format")
        .into_decoder()
        .expect("into decoder");
    let raw_exif = decoder
        .exif_metadata()
        .expect("read exif")
        .expect("sample_exif_gps.jpg must contain EXIF metadata");
    assert!(
        raw_exif
            .windows(b"GPS_SECRET_CAM_1234".len())
            .any(|w| w == b"GPS_SECRET_CAM_1234"),
        "sample_exif_gps.jpg EXIF must contain GPS marker"
    );

    // Strip vs preserve on JPEG and PNG outputs
    for target in [ConvertFormat::Jpeg, ConvertFormat::Png] {
        let stripped = convert_to_memory(
            &exif_path,
            &ConvertOptions {
                format: target,
                strip_metadata: true,
                ..Default::default()
            },
        )
        .unwrap_or_else(|e| panic!("strip metadata -> {target:?} failed: {e}"));

        let mut stripped_dec = ImageReader::new(Cursor::new(&stripped.bytes))
            .with_guessed_format()
            .expect("guess stripped")
            .into_decoder()
            .expect("decoder stripped");
        assert!(
            stripped_dec.exif_metadata().expect("exif check").is_none(),
            "EXIF must be stripped for {target:?}"
        );
        assert!(
            !stripped
                .bytes
                .windows(b"GPS_SECRET_CAM_1234".len())
                .any(|w| w == b"GPS_SECRET_CAM_1234"),
            "GPS marker bytes must not remain when stripped for {target:?}"
        );

        let preserved = convert_to_memory(
            &exif_path,
            &ConvertOptions {
                format: target,
                strip_metadata: false,
                ..Default::default()
            },
        )
        .unwrap_or_else(|e| panic!("preserve metadata -> {target:?} failed: {e}"));

        let mut preserved_dec = ImageReader::new(Cursor::new(&preserved.bytes))
            .with_guessed_format()
            .expect("guess preserved")
            .into_decoder()
            .expect("decoder preserved");
        let preserved_exif = preserved_dec
            .exif_metadata()
            .expect("exif check")
            .expect("EXIF must be preserved when strip_metadata is false");
        assert!(
            preserved_exif
                .windows(b"GPS_SECRET_CAM_1234".len())
                .any(|w| w == b"GPS_SECRET_CAM_1234"),
            "preserved EXIF must retain GPS marker for {target:?}"
        );
    }
}
