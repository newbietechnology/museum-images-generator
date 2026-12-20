use museum_image_generator_lib::model::error::AppError;
use serde_json::json;

#[test]
fn code_matches_all_variants() {
    assert_eq!(
        AppError::ErrImageDecode("bad header".into()).code(),
        "ErrImageDecode"
    );
    assert_eq!(
        AppError::ErrOutputNotWritable("C:/ro".into()).code(),
        "ErrOutputNotWritable"
    );
    assert_eq!(
        AppError::ErrModelMissing("birefnet".into()).code(),
        "ErrModelMissing"
    );
    assert_eq!(
        AppError::ErrModelChecksum("isnet.onnx".into()).code(),
        "ErrModelChecksum"
    );
    assert_eq!(
        AppError::ErrDiskSpace { needed_mb: 512 }.code(),
        "ErrDiskSpace"
    );
    assert_eq!(
        AppError::ErrGpuExecution("dml error".into()).code(),
        "ErrGpuExecution"
    );
    assert_eq!(
        AppError::ErrYtUnavailable("private".into()).code(),
        "ErrYtUnavailable"
    );
    assert_eq!(AppError::ErrNetworkOffline.code(), "ErrNetworkOffline");
    assert_eq!(AppError::ErrCancelled.code(), "ErrCancelled");
    assert_eq!(
        AppError::ErrValidation("invalid email".into()).code(),
        "ErrValidation"
    );
    assert_eq!(
        AppError::ErrSupportSubmit("timeout".into()).code(),
        "ErrSupportSubmit"
    );
}

#[test]
fn serializes_with_code_tag_and_details() {
    let unit_err =
        serde_json::to_value(AppError::ErrNetworkOffline).expect("unit error should serialize");
    assert_eq!(unit_err, json!({ "code": "ErrNetworkOffline" }));

    let tuple_err = serde_json::to_value(AppError::ErrImageDecode("corrupt".into()))
        .expect("tuple error should serialize");
    assert_eq!(
        tuple_err,
        json!({ "code": "ErrImageDecode", "details": "corrupt" })
    );

    let struct_err = serde_json::to_value(AppError::ErrDiskSpace { needed_mb: 1024 })
        .expect("struct error should serialize");
    assert_eq!(
        struct_err,
        json!({ "code": "ErrDiskSpace", "details": { "needed_mb": 1024 } })
    );
}

#[test]
fn display_formats_messages() {
    assert_eq!(
        AppError::ErrDiskSpace { needed_mb: 256 }.to_string(),
        "Insufficient disk space: needed 256 MB"
    );
    assert_eq!(AppError::ErrCancelled.to_string(), "Operation cancelled");
}

#[test]
fn logged_hooks_preserve_error_without_panicking() {
    let err = AppError::ErrValidation("bad input".into()).logged("tests::model_error");
    assert_eq!(err, AppError::ErrValidation("bad input".into()));

    let routed =
        AppError::ErrSupportSubmit("http 500".into()).logged_at("tests::model_error", "/settings");
    assert_eq!(routed, AppError::ErrSupportSubmit("http 500".into()));
}
