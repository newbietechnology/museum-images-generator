use image::{ImageFormat, Rgb, RgbImage};
use museum_image_generator_lib::features::thumbnail::dto::{
    YtThumbnailQuality, YtThumbnailVariant,
};
use museum_image_generator_lib::features::thumbnail::service::{
    DownloadedThumbnail, OfficialThumbnailDownloader, download_official_thumbnail, fetch_metadata,
    is_allowed_youtube_thumbnail_url, parse_ytdlp_metadata_json, validate_youtube_url,
};
use museum_image_generator_lib::model::error::AppError;
use museum_image_generator_lib::services::sidecar_yt::{SidecarOutput, YtSidecarRunner};
use std::fs;
use std::future::Future;
use std::io::Cursor;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use uuid::Uuid;

struct MockSidecarRunner {
    recorded_args: Arc<Mutex<Vec<Vec<String>>>>,
    response: Result<SidecarOutput, AppError>,
}

impl MockSidecarRunner {
    fn ok(stdout: &str) -> Self {
        Self {
            recorded_args: Arc::new(Mutex::new(Vec::new())),
            response: Ok(SidecarOutput {
                stdout: stdout.to_string(),
                stderr: String::new(),
                exit_code: 0,
            }),
        }
    }

    fn exit_error(exit_code: i32, stderr: &str) -> Self {
        Self {
            recorded_args: Arc::new(Mutex::new(Vec::new())),
            response: Ok(SidecarOutput {
                stdout: String::new(),
                stderr: stderr.to_string(),
                exit_code,
            }),
        }
    }
}

impl YtSidecarRunner for MockSidecarRunner {
    fn run_ytdlp<'a>(
        &'a self,
        args: &'a [String],
    ) -> Pin<Box<dyn Future<Output = Result<SidecarOutput, AppError>> + Send + 'a>> {
        let args_vec = args.to_vec();
        let recorded = self.recorded_args.clone();
        let result = match &self.response {
            Ok(out) => Ok(out.clone()),
            Err(AppError::ErrNetworkOffline) => Err(AppError::ErrNetworkOffline),
            Err(AppError::ErrYtUnavailable(msg)) => Err(AppError::ErrYtUnavailable(msg.clone())),
            Err(AppError::ErrValidation(msg)) => Err(AppError::ErrValidation(msg.clone())),
            Err(other) => Err(AppError::ErrYtUnavailable(other.to_string())),
        };
        Box::pin(async move {
            recorded.lock().expect("lock args").push(args_vec);
            result
        })
    }
}

struct MockThumbnailDownloader {
    recorded_urls: Arc<Mutex<Vec<String>>>,
    response: Result<DownloadedThumbnail, AppError>,
}

impl MockThumbnailDownloader {
    fn ok(bytes: Vec<u8>) -> Self {
        Self {
            recorded_urls: Arc::new(Mutex::new(Vec::new())),
            response: Ok(DownloadedThumbnail { bytes }),
        }
    }

    fn err(err: AppError) -> Self {
        Self {
            recorded_urls: Arc::new(Mutex::new(Vec::new())),
            response: Err(err),
        }
    }
}

impl OfficialThumbnailDownloader for MockThumbnailDownloader {
    fn fetch_bytes<'a>(
        &'a self,
        url: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<DownloadedThumbnail, AppError>> + Send + 'a>> {
        let url_owned = url.to_string();
        let recorded = self.recorded_urls.clone();
        let result = match &self.response {
            Ok(ok) => Ok(ok.clone()),
            Err(AppError::ErrNetworkOffline) => Err(AppError::ErrNetworkOffline),
            Err(AppError::ErrYtUnavailable(msg)) => Err(AppError::ErrYtUnavailable(msg.clone())),
            Err(AppError::ErrValidation(msg)) => Err(AppError::ErrValidation(msg.clone())),
            Err(other) => Err(AppError::ErrYtUnavailable(other.to_string())),
        };
        Box::pin(async move {
            recorded.lock().expect("lock urls").push(url_owned);
            result
        })
    }
}

fn encode_test_jpeg() -> Vec<u8> {
    let img = RgbImage::from_pixel(16, 9, Rgb([210, 45, 30]));
    let mut bytes = Vec::new();
    img.write_to(&mut Cursor::new(&mut bytes), ImageFormat::Jpeg)
        .expect("encode jpeg");
    bytes
}

fn make_temp_dir(prefix: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("{prefix}-{}", Uuid::new_v4()));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn validate_youtube_url_accepts_watch_mobile_short_and_shorts_and_strips_extra_params() {
    let watch =
        validate_youtube_url("  https://www.youtube.com/watch?v=dQw4w9WgXcQ&list=PL12345&t=42s  ")
            .expect("valid watch URL");
    assert_eq!(watch.video_id, "dQw4w9WgXcQ");
    assert_eq!(
        watch.normalized_url,
        "https://www.youtube.com/watch?v=dQw4w9WgXcQ"
    );
    assert!(!watch.is_shorts);

    let mobile = validate_youtube_url("http://m.youtube.com/watch?feature=share&v=abcDEF_12-9")
        .expect("valid mobile URL");
    assert_eq!(mobile.video_id, "abcDEF_12-9");
    assert_eq!(
        mobile.normalized_url,
        "https://www.youtube.com/watch?v=abcDEF_12-9"
    );
    assert!(!mobile.is_shorts);

    let short = validate_youtube_url("https://youtu.be/dQw4w9WgXcQ?si=tracking123")
        .expect("valid youtu.be URL");
    assert_eq!(short.video_id, "dQw4w9WgXcQ");
    assert_eq!(
        short.normalized_url,
        "https://www.youtube.com/watch?v=dQw4w9WgXcQ"
    );
    assert!(!short.is_shorts);

    let shorts = validate_youtube_url("https://youtube.com/shorts/abcdefghijk?feature=share")
        .expect("valid shorts URL");
    assert_eq!(shorts.video_id, "abcdefghijk");
    assert_eq!(
        shorts.normalized_url,
        "https://www.youtube.com/shorts/abcdefghijk"
    );
    assert!(shorts.is_shorts);
}

#[test]
fn validate_youtube_url_rejects_malicious_non_youtube_and_malformed_inputs() {
    let invalid_cases = [
        "",
        "   ",
        "-https://youtu.be/dQw4w9WgXcQ",
        "--exec=calc https://youtu.be/dQw4w9WgXcQ",
        "file:///etc/passwd",
        "javascript:alert(1)",
        "https://youtube.com.evil.com/watch?v=dQw4w9WgXcQ",
        "https://user:pass@www.youtube.com/watch?v=dQw4w9WgXcQ",
        "https://www.youtube.com/watch?v=short",
        "https://www.youtube.com/watch?v=toolong123456",
        "https://www.youtube.com/watch?v=bad$char123",
        "https://www.youtube.com/channel/UC1234567890",
        "https://youtu.be/",
        "https://www.youtube.com/shorts/",
        "https://www.youtube.com/watch?v=dQw4w9WgXcQ\n--exec",
    ];

    for raw in invalid_cases {
        let err =
            validate_youtube_url(raw).expect_err(&format!("expected URL '{raw}' to be rejected"));
        assert!(
            matches!(err, AppError::ErrValidation(_)),
            "expected ErrValidation for '{raw}', got {err:?}"
        );
    }
}

#[test]
fn parse_ytdlp_metadata_json_extracts_chapters_captions_and_sanitizes_thumbnails() {
    let sample_json = r#"{
        "id": "dQw4w9WgXcQ",
        "title": "Museum Gallery Walkthrough",
        "description": "Inside the newly restored ceramic wing.",
        "duration": 612.8,
        "chapters": [
            { "title": "Intro", "start_time": 0.0, "end_time": 45.0 },
            { "title": "Main Hall", "start_time": 45.0, "end_time": 612.0 }
        ],
        "subtitles": {
            "id": [{ "ext": "vtt", "url": "https://example.invalid/id.vtt" }]
        },
        "automatic_captions": {
            "en": [{ "ext": "vtt", "url": "https://example.invalid/en.vtt" }],
            "empty_lang": []
        },
        "thumbnails": [
            { "id": "0", "url": "http://evil.example.com/ssrf.jpg", "width": 1280, "height": 720 },
            { "id": "1", "url": "https://i.ytimg.com/vi/dQw4w9WgXcQ/mqdefault.jpg", "width": 320, "height": 180 },
            { "id": "2", "url": "https://i.ytimg.com/vi/dQw4w9WgXcQ/maxresdefault.jpg", "width": 1280, "height": 720 }
        ]
    }"#;

    let metadata =
        parse_ytdlp_metadata_json(sample_json, "dQw4w9WgXcQ").expect("parse metadata JSON");

    assert_eq!(metadata.id, "dQw4w9WgXcQ");
    assert_eq!(metadata.title, "Museum Gallery Walkthrough");
    assert_eq!(
        metadata.description,
        "Inside the newly restored ceramic wing."
    );
    assert_eq!(metadata.duration_sec, 613);
    assert_eq!(metadata.chapters.len(), 2);
    assert_eq!(metadata.chapters[0].title, "Intro");
    assert_eq!(metadata.chapters[1].start_time_sec, 45.0);
    assert!(metadata.captions_available);
    assert_eq!(
        metadata.caption_languages,
        vec!["en".to_string(), "id".to_string()]
    );

    assert!(
        metadata
            .thumbnails
            .iter()
            .all(|thumb| !thumb.url.contains("evil.example.com")),
        "non-YouTube thumbnail URLs must be filtered out"
    );
    assert_eq!(
        metadata
            .thumbnails
            .iter()
            .map(|t| t.quality)
            .collect::<Vec<_>>(),
        vec![
            YtThumbnailQuality::Maxres,
            YtThumbnailQuality::Sd,
            YtThumbnailQuality::Hq,
            YtThumbnailQuality::Mq,
        ]
    );
    assert_eq!(
        metadata.thumbnails[0],
        YtThumbnailVariant {
            quality: YtThumbnailQuality::Maxres,
            url: "https://i.ytimg.com/vi/dQw4w9WgXcQ/maxresdefault.jpg".to_string(),
            width: Some(1280),
            height: Some(720),
        }
    );
}

#[test]
fn parse_ytdlp_metadata_json_marks_captions_unavailable_when_empty() {
    let sample_json = r#"{
        "id": "dQw4w9WgXcQ",
        "title": "Silent Tour",
        "description": null,
        "duration": 90,
        "subtitles": {},
        "automatic_captions": null,
        "thumbnails": []
    }"#;

    let metadata =
        parse_ytdlp_metadata_json(sample_json, "dQw4w9WgXcQ").expect("parse minimal metadata");
    assert!(!metadata.captions_available);
    assert!(metadata.caption_languages.is_empty());
    assert_eq!(metadata.description, "");
    assert_eq!(metadata.thumbnails.len(), 4);
}

#[tokio::test]
async fn fetch_metadata_invokes_sidecar_with_normalized_url_and_maps_errors() {
    let runner = MockSidecarRunner::ok(
        r#"{
            "id": "dQw4w9WgXcQ",
            "title": "Exhibit Preview",
            "description": "Short tour",
            "duration": 120,
            "subtitles": {"en": [{"ext": "vtt"}]}
        }"#,
    );

    let metadata = fetch_metadata(
        &runner,
        "https://youtu.be/dQw4w9WgXcQ?si=stripme&list=PL999",
    )
    .await
    .expect("fetch metadata");

    assert_eq!(metadata.id, "dQw4w9WgXcQ");
    assert!(metadata.captions_available);

    {
        let recorded = runner.recorded_args.lock().expect("lock args");
        assert_eq!(recorded.len(), 1);
        assert_eq!(
            recorded[0].last().map(String::as_str),
            Some("https://www.youtube.com/watch?v=dQw4w9WgXcQ")
        );
    }

    let private_runner =
        MockSidecarRunner::exit_error(1, "ERROR: [youtube] dQw4w9WgXcQ: Private video");
    let err = fetch_metadata(&private_runner, "https://youtu.be/dQw4w9WgXcQ")
        .await
        .expect_err("private video should fail");
    assert!(matches!(err, AppError::ErrYtUnavailable(_)));

    let offline_runner = MockSidecarRunner::exit_error(
        1,
        "ERROR: Unable to download webpage: <urlopen error [Errno 11001] getaddrinfo failed>",
    );
    let err = fetch_metadata(&offline_runner, "https://youtu.be/dQw4w9WgXcQ")
        .await
        .expect_err("offline run should fail");
    assert_eq!(err, AppError::ErrNetworkOffline);
}

#[tokio::test]
async fn download_official_thumbnail_saves_atomically_with_auto_rename_and_validates_payloads() {
    let out_dir = make_temp_dir("mig-yt-thumb");
    let jpeg_bytes = encode_test_jpeg();
    let downloader = MockThumbnailDownloader::ok(jpeg_bytes.clone());

    let first = download_official_thumbnail(
        &downloader,
        "https://youtu.be/dQw4w9WgXcQ",
        "maxres",
        &out_dir,
    )
    .await
    .expect("first thumbnail download");
    assert_eq!(
        first.file_name().and_then(|n| n.to_str()),
        Some("dQw4w9WgXcQ_maxres.jpg")
    );
    assert_eq!(fs::read(&first).expect("read saved thumb"), jpeg_bytes);

    let second = download_official_thumbnail(
        &downloader,
        "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
        "maxres",
        &out_dir,
    )
    .await
    .expect("second thumbnail auto-rename download");
    assert_eq!(
        second.file_name().and_then(|n| n.to_str()),
        Some("dQw4w9WgXcQ_maxres (1).jpg")
    );

    {
        let recorded_urls = downloader.recorded_urls.lock().expect("lock urls");
        assert_eq!(
            recorded_urls[0],
            "https://i.ytimg.com/vi/dQw4w9WgXcQ/maxresdefault.jpg"
        );
    }

    // Zero leftover .tmp files in output directory.
    let tmp_entries: Vec<_> = fs::read_dir(&out_dir)
        .expect("read out_dir")
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
        .collect();
    assert!(tmp_entries.is_empty(), "expected zero leftover .tmp files");

    // Reject unknown quality before calling downloader.
    let bad_quality =
        download_official_thumbnail(&downloader, "https://youtu.be/dQw4w9WgXcQ", "8k", &out_dir)
            .await
            .expect_err("invalid quality must fail");
    assert!(matches!(bad_quality, AppError::ErrValidation(_)));

    // Reject non-image HTML payload.
    let html_downloader = MockThumbnailDownloader::ok(b"<html>404 Not Found</html>".to_vec());
    let bad_img = download_official_thumbnail(
        &html_downloader,
        "https://youtu.be/dQw4w9WgXcQ",
        "hq",
        &out_dir,
    )
    .await
    .expect_err("non-image response must fail");
    assert!(matches!(bad_img, AppError::ErrImageDecode(_)));

    // Reject oversized > 10 MiB payload.
    let huge_downloader = MockThumbnailDownloader::ok(vec![0u8; 10 * 1024 * 1024 + 1]);
    let huge_err = download_official_thumbnail(
        &huge_downloader,
        "https://youtu.be/dQw4w9WgXcQ",
        "hq",
        &out_dir,
    )
    .await
    .expect_err("oversized payload must fail");
    assert!(matches!(huge_err, AppError::ErrValidation(_)));

    // Propagate 404 / offline errors cleanly.
    let not_found = MockThumbnailDownloader::err(AppError::ErrYtUnavailable(
        "Requested thumbnail quality is unavailable".to_string(),
    ));
    let nf_err = download_official_thumbnail(
        &not_found,
        "https://youtu.be/dQw4w9WgXcQ",
        "maxres",
        &out_dir,
    )
    .await
    .expect_err("404 must map to ErrYtUnavailable");
    assert!(matches!(nf_err, AppError::ErrYtUnavailable(_)));

    let offline = MockThumbnailDownloader::err(AppError::ErrNetworkOffline);
    let off_err =
        download_official_thumbnail(&offline, "https://youtu.be/dQw4w9WgXcQ", "hq", &out_dir)
            .await
            .expect_err("network failure must map to ErrNetworkOffline");
    assert_eq!(off_err, AppError::ErrNetworkOffline);

    // Reject non-directory output path.
    let file_path = out_dir.join("not-a-dir.txt");
    fs::write(&file_path, b"file").expect("create regular file");
    let not_dir_err = download_official_thumbnail(
        &downloader,
        "https://youtu.be/dQw4w9WgXcQ",
        "mq",
        &file_path,
    )
    .await
    .expect_err("file output path must fail");
    assert!(matches!(not_dir_err, AppError::ErrOutputNotWritable(_)));

    let _ = fs::remove_dir_all(&out_dir);
}

#[test]
fn allowed_youtube_thumbnail_url_strictly_pins_official_cdn_hosts() {
    assert!(is_allowed_youtube_thumbnail_url(
        "https://i.ytimg.com/vi/dQw4w9WgXcQ/maxresdefault.jpg"
    ));
    assert!(is_allowed_youtube_thumbnail_url(
        "https://i9.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg"
    ));
    assert!(is_allowed_youtube_thumbnail_url(
        "https://img.youtube.com/vi/dQw4w9WgXcQ/sddefault.jpg"
    ));

    for bad in [
        "http://i.ytimg.com/vi/dQw4w9WgXcQ/maxresdefault.jpg",
        "https://.ytimg.com/vi/dQw4w9WgXcQ/maxresdefault.jpg",
        "https://s.ytimg.com/yts/img/pixel.png",
        "https://127.0.0.1/maxresdefault.jpg",
        "https://169.254.169.254/latest/meta-data/",
        "https://i.ytimg.com:8443/vi/dQw4w9WgXcQ/maxresdefault.jpg",
        "https://user@i.ytimg.com/vi/dQw4w9WgXcQ/maxresdefault.jpg",
    ] {
        assert!(
            !is_allowed_youtube_thumbnail_url(bad),
            "expected disallowed thumbnail URL '{bad}' to be rejected"
        );
    }
}
