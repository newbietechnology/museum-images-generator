use image::{ImageFormat, Rgba, RgbaImage};
use museum_image_generator_lib::format_greeting;
use std::io::Cursor;

#[test]
fn greet_formats_standard_empty_and_unicode_names() {
    assert_eq!(
        format_greeting("Museum"),
        "Hello, Museum! You've been greeted from Rust!"
    );
    assert_eq!(
        format_greeting(""),
        "Hello, ! You've been greeted from Rust!"
    );
    assert_eq!(
        format_greeting("Galeri Foto"),
        "Hello, Galeri Foto! You've been greeted from Rust!"
    );
}

#[test]
fn image_crate_png_roundtrip_preserves_dimensions_and_rgba() {
    let mut source = RgbaImage::new(2, 2);
    source.put_pixel(0, 0, Rgba([255, 0, 0, 255]));
    source.put_pixel(1, 0, Rgba([0, 255, 0, 128]));
    source.put_pixel(0, 1, Rgba([0, 0, 255, 64]));
    source.put_pixel(1, 1, Rgba([255, 255, 255, 0]));

    let mut encoded = Cursor::new(Vec::new());
    source
        .write_to(&mut encoded, ImageFormat::Png)
        .expect("in-memory PNG encoding should succeed");

    let decoded = image::load_from_memory(encoded.get_ref())
        .expect("in-memory PNG decoding should succeed")
        .to_rgba8();

    assert_eq!(decoded.dimensions(), (2, 2));
    assert_eq!(*decoded.get_pixel(0, 0), Rgba([255, 0, 0, 255]));
    assert_eq!(*decoded.get_pixel(1, 0), Rgba([0, 255, 0, 128]));
    assert_eq!(*decoded.get_pixel(0, 1), Rgba([0, 0, 255, 64]));
    assert_eq!(*decoded.get_pixel(1, 1), Rgba([255, 255, 255, 0]));
}
