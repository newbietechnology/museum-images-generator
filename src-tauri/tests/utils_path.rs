use museum_image_generator_lib::utils::path::{
    MAX_FILENAME_SUFFIX_LEN, format_filename, format_numbered_filename, format_output_stem,
    is_invalid_filename_char, is_valid_filename_suffix, normalize_extension,
};

#[test]
fn invalid_filename_characters_and_suffix_validation() {
    for ch in ['/', '\\', '<', '>', ':', '"', '|', '?', '*', '\0', '\n'] {
        assert!(is_invalid_filename_char(ch));
    }
    assert!(!is_invalid_filename_char('_'));
    assert!(!is_invalid_filename_char('{'));
    assert!(!is_invalid_filename_char('}'));

    assert!(is_valid_filename_suffix(""));
    assert!(is_valid_filename_suffix("_compressed"));
    assert!(is_valid_filename_suffix("{name}_nobg"));
    assert!(is_valid_filename_suffix(
        &"a".repeat(MAX_FILENAME_SUFFIX_LEN)
    ));
    assert!(!is_valid_filename_suffix(
        &"a".repeat(MAX_FILENAME_SUFFIX_LEN + 1)
    ));
    assert!(!is_valid_filename_suffix("../escape"));
    assert!(!is_valid_filename_suffix("bad:name"));
}

#[test]
fn format_output_stem_supports_plain_suffix_and_name_template() {
    assert_eq!(
        format_output_stem("portrait", "_compressed"),
        "portrait_compressed"
    );
    assert_eq!(
        format_output_stem("portrait", "{name}_nobg"),
        "portrait_nobg"
    );
    assert_eq!(
        format_output_stem("portrait", "yt_{name}_v2"),
        "yt_portrait_v2"
    );
    assert_eq!(format_output_stem("portrait", ""), "portrait");
}

#[test]
fn normalize_extension_and_filename_formatters() {
    assert_eq!(normalize_extension(".PNG"), Some("png".to_string()));
    assert_eq!(normalize_extension("  ..WebP "), Some("webp".to_string()));
    assert_eq!(normalize_extension(""), None);
    assert_eq!(normalize_extension("..."), None);
    assert_eq!(normalize_extension("tar.gz"), None);
    assert_eq!(normalize_extension("png/bad"), None);

    assert_eq!(format_filename("photo_nobg", Some("png")), "photo_nobg.png");
    assert_eq!(format_filename("photo_nobg", None), "photo_nobg");
    assert_eq!(
        format_numbered_filename("photo_nobg", 1, Some("png")),
        "photo_nobg (1).png"
    );
    assert_eq!(
        format_numbered_filename("photo_nobg", 2, None),
        "photo_nobg (2)"
    );
}
