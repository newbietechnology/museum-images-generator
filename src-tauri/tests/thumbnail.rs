use image::{ImageFormat, Rgb, RgbImage};
use museum_image_generator_lib::commands::thumbnail::validate_yt_analyze_payload;
use museum_image_generator_lib::features::thumbnail::captions::{
    MAX_TRANSCRIPT_CHARS, extract_best_transcript_from_dir, parse_srt_cues, parse_vtt_cues,
};
use museum_image_generator_lib::features::thumbnail::dto::{
    YT_MAX_MANUAL_TAKES, YtChapter, YtFrameScanConfig, YtPrepareProgress, YtPrepareStage,
    YtThumbnailQuality, YtThumbnailVariant, YtTranscriptSource,
};
use museum_image_generator_lib::features::thumbnail::frames::{
    build_ffmpeg_scan_args, compute_frame_scan_plan, parse_ffmpeg_probe_output,
    parse_ffmpeg_progress_out_time_sec, parse_ffmpeg_showinfo_pts_time, scan_video_frames,
};
use museum_image_generator_lib::features::thumbnail::service::{
    DownloadedThumbnail, LONG_VIDEO_THRESHOLD_SECS, OfficialThumbnailDownloader, YtPrepareOptions,
    YtSessionStore, capture_timeline_take, compute_long_video_segments, discard_staged_session,
    download_official_thumbnail, fetch_metadata, is_allowed_youtube_thumbnail_url,
    is_supported_local_video_extension, parse_ytdlp_metadata_json, prepare_local_video,
    prepare_local_video_session, prepare_video_session, prepare_youtube_video_preview,
    remove_timeline_take, validate_manual_take_timestamps, validate_youtube_url,
};
use museum_image_generator_lib::model::error::AppError;
use museum_image_generator_lib::model::job::JobPayload;
use museum_image_generator_lib::services::model_manager::download::DiskSpaceChecker;
use museum_image_generator_lib::services::sidecar_yt::{
    SidecarKind, SidecarOutput, SidecarRunOptions, YT_SESSIONS_SUBDIR, YtSidecarRunner,
    run_binary_with_options,
};
use serde_json::{Map, Value};
use std::fs;
use std::future::Future;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use tokio_util::sync::CancellationToken;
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

    fn run_sidecar<'a>(
        &'a self,
        _kind: SidecarKind,
        args: &'a [String],
        _options: SidecarRunOptions,
    ) -> Pin<Box<dyn Future<Output = Result<SidecarOutput, AppError>> + Send + 'a>> {
        self.run_ytdlp(args)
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

#[test]
fn parse_vtt_cues_strips_tags_headers_notes_and_deduplicates_rolling_lines() {
    let raw = "\u{feff}WEBVTT
Kind: captions
Language: en

NOTE this comment block should be ignored
still ignored

00:00:00.500 --> 00:00:02.000 align:start position:0%
Welcome <00:00:01.000><c>to</c> the &amp; museum&nbsp;tour

00:00:02.000 --> 00:00:04.250
Welcome to the & museum tour
Today we restore an ancient painting

00:00:04.250 --> 00:00:06.000
Today we restore an ancient painting
";

    let cues = parse_vtt_cues(raw);
    assert_eq!(
        cues.len(),
        2,
        "rolling duplicate lines must collapse into 2 cues, got {cues:?}"
    );
    assert!((cues[0].start_sec - 0.5).abs() < 1e-3);
    assert!((cues[0].end_sec - 2.0).abs() < 1e-3);
    assert_eq!(cues[0].text, "Welcome to the & museum tour");
    assert_eq!(cues[1].text, "Today we restore an ancient painting");
}

#[test]
fn parse_srt_cues_parses_comma_timestamps_and_multiline_blocks() {
    let raw = "1
00:01:02,500 --> 00:01:05,000
<i>First</i> line
Second &quot;line&quot;

2
00:01:06,000 --> 00:01:08,250
Final beat
";

    let cues = parse_srt_cues(raw);
    assert_eq!(cues.len(), 2);
    assert!((cues[0].start_sec - 62.5).abs() < 1e-3);
    assert!((cues[0].end_sec - 65.0).abs() < 1e-3);
    assert_eq!(cues[0].text, "First line Second \"line\"");
    assert_eq!(cues[1].text, "Final beat");
}

#[test]
fn extract_best_transcript_prefers_language_and_handles_missing_files() {
    let empty_dir = make_temp_dir("mig-captions-empty");
    let empty = extract_best_transcript_from_dir(&empty_dir, &["id".to_string(), "en".to_string()])
        .expect("missing captions must succeed cleanly");
    assert_eq!(empty.source, YtTranscriptSource::None);
    assert!(empty.cues.is_empty());
    assert!(empty.full_text.is_empty());
    let _ = fs::remove_dir_all(&empty_dir);

    let dir = make_temp_dir("mig-captions-pref");
    fs::write(
        dir.join("video.en.vtt"),
        "WEBVTT\n\n00:00:01.000 --> 00:00:03.000\nEnglish caption\n",
    )
    .expect("write en vtt");
    fs::write(
        dir.join("video.id.vtt"),
        format!(
            "WEBVTT\n\n00:00:01.000 --> 00:00:03.000\n{}\n",
            "Halo museum ".repeat(2000)
        ),
    )
    .expect("write id vtt");

    let transcript = extract_best_transcript_from_dir(&dir, &["id".to_string(), "en".to_string()])
        .expect("extract preferred id transcript");
    assert_eq!(transcript.language.as_deref(), Some("id"));
    assert_eq!(transcript.source, YtTranscriptSource::Captions);
    assert!(!transcript.cues.is_empty());
    assert!(
        transcript.full_text.chars().count() <= MAX_TRANSCRIPT_CHARS,
        "transcript full_text must stay bounded to <= {MAX_TRANSCRIPT_CHARS} chars"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn compute_long_video_segments_caps_videos_over_two_hours() {
    assert!(compute_long_video_segments(LONG_VIDEO_THRESHOLD_SECS, &[]).is_empty());
    assert!(compute_long_video_segments(600, &[]).is_empty());

    let chapters = vec![
        YtChapter {
            title: "Intro".into(),
            start_time_sec: 0.0,
            end_time_sec: 1200.0,
        },
        YtChapter {
            title: "Act 1".into(),
            start_time_sec: 1200.0,
            end_time_sec: 3600.0,
        },
        YtChapter {
            title: "Act 2".into(),
            start_time_sec: 3600.0,
            end_time_sec: 7200.0,
        },
        YtChapter {
            title: "Finale".into(),
            start_time_sec: 7200.0,
            end_time_sec: 10800.0,
        },
    ];
    let chapter_segments = compute_long_video_segments(10_800, &chapters);
    assert_eq!(chapter_segments.len(), 4);
    assert_eq!(chapter_segments[0], "*0-60");
    assert_eq!(chapter_segments[1], "*1200-1260");
    assert_eq!(chapter_segments[3], "*7200-7260");

    let uniform_segments = compute_long_video_segments(10_800, &[]);
    assert!((4..=8).contains(&uniform_segments.len()));
    for seg in &uniform_segments {
        let stripped = seg.strip_prefix('*').expect("segment must start with '*'");
        let (start_s, end_s) = stripped
            .split_once('-')
            .expect("segment must be *start-end");
        let start: u64 = start_s.parse().expect("parse start");
        let end: u64 = end_s.parse().expect("parse end");
        assert!(end > start && end - start <= 60 && end <= 10_800);
    }
}

struct FixedDiskChecker {
    available_bytes: u64,
}

impl DiskSpaceChecker for FixedDiskChecker {
    fn available_bytes(&self, _path: &Path) -> Result<u64, AppError> {
        Ok(self.available_bytes)
    }
}

#[derive(Clone, Copy)]
enum MockPipelineMode {
    Success,
    CaptionRateLimited,
    ZeroFrames,
    GplFfmpeg,
}

type RecordedSidecarCalls = Arc<Mutex<Vec<(SidecarKind, Vec<String>)>>>;

struct PipelineMockRunner {
    mode: MockPipelineMode,
    metadata_json: String,
    calls: RecordedSidecarCalls,
}

impl YtSidecarRunner for PipelineMockRunner {
    fn run_ytdlp<'a>(
        &'a self,
        args: &'a [String],
    ) -> Pin<Box<dyn Future<Output = Result<SidecarOutput, AppError>> + Send + 'a>> {
        let args_owned = args.to_vec();
        let calls = Arc::clone(&self.calls);
        let json = self.metadata_json.clone();
        Box::pin(async move {
            calls
                .lock()
                .expect("lock calls")
                .push((SidecarKind::YtDlp, args_owned));
            Ok(SidecarOutput {
                stdout: json,
                stderr: String::new(),
                exit_code: 0,
            })
        })
    }

    fn run_sidecar<'a>(
        &'a self,
        kind: SidecarKind,
        args: &'a [String],
        options: SidecarRunOptions,
    ) -> Pin<Box<dyn Future<Output = Result<SidecarOutput, AppError>> + Send + 'a>> {
        let args_owned = args.to_vec();
        let calls = Arc::clone(&self.calls);
        let mode = self.mode;

        Box::pin(async move {
            if options.cancel.is_cancelled() {
                return Err(AppError::ErrCancelled);
            }
            calls
                .lock()
                .expect("lock calls")
                .push((kind, args_owned.clone()));

            match kind {
                SidecarKind::YtDlp => {
                    let output_idx = args_owned
                        .iter()
                        .position(|a| a == "--output")
                        .expect("download args must include --output");
                    let template_path = PathBuf::from(&args_owned[output_idx + 1]);
                    let media_dir = template_path.parent().expect("media dir parent");

                    if args_owned.iter().any(|a| a == "--skip-download") {
                        if matches!(mode, MockPipelineMode::CaptionRateLimited) {
                            return Ok(SidecarOutput {
                                stdout: String::new(),
                                stderr: "ERROR: Unable to download video subtitles for 'id': HTTP Error 429: Too Many Requests".to_string(),
                                exit_code: 1,
                            });
                        }
                        fs::write(
                            media_dir.join("video.en.vtt"),
                            "WEBVTT\n\n00:00:01.000 --> 00:00:03.000\nMuseum restoration guide\n",
                        )
                        .expect("write vtt");
                    } else {
                        fs::write(media_dir.join("video.mp4"), vec![0u8; 4096]).expect("write mp4");
                        if let Some(cb) = &options.on_line {
                            cb("MIG_PROGRESS| 50.0%|2048|4096|4096");
                            cb("MIG_PROGRESS|100.0%|4096|4096|4096");
                        }
                    }

                    Ok(SidecarOutput {
                        stdout: String::new(),
                        stderr: String::new(),
                        exit_code: 0,
                    })
                }
                SidecarKind::Ffmpeg => {
                    if args_owned.iter().any(|a| a == "-version") {
                        let banner = match mode {
                            MockPipelineMode::GplFfmpeg => {
                                "ffmpeg version n8.1.3-gpl\nconfiguration: --enable-gpl"
                            }
                            _ => "ffmpeg version n8.1.3-lgpl\nconfiguration: --disable-gpl",
                        };
                        return Ok(SidecarOutput {
                            stdout: banner.to_string(),
                            stderr: String::new(),
                            exit_code: 0,
                        });
                    }

                    if matches!(
                        mode,
                        MockPipelineMode::Success | MockPipelineMode::CaptionRateLimited
                    ) {
                        let out_pattern =
                            PathBuf::from(args_owned.last().expect("ffmpeg output pattern"));
                        let frames_dir = out_pattern.parent().expect("frames dir parent");
                        let jpeg = encode_test_jpeg();
                        for idx in 1..=3 {
                            fs::write(frames_dir.join(format!("frame_{idx:04}.jpg")), &jpeg)
                                .expect("write scanned frame");
                        }
                        if let Some(cb) = &options.on_line {
                            cb("out_time_us=15000000");
                            cb("[Parsed_showinfo_2 @ 000] n:   0 pts:  1000 pts_time:1.000");
                            cb("[Parsed_showinfo_2 @ 000] n:   1 pts: 12000 pts_time:12.500");
                            cb("[Parsed_showinfo_2 @ 000] n:   2 pts: 25000 pts_time:25.250");
                            cb("out_time_us=30000000");
                        }
                    }

                    Ok(SidecarOutput {
                        stdout: String::new(),
                        stderr: String::new(),
                        exit_code: 0,
                    })
                }
            }
        })
    }
}

#[test]
fn compute_frame_scan_plan_scales_interval_across_short_standard_and_long_videos() {
    let cfg = YtFrameScanConfig::default();

    let short = compute_frame_scan_plan(10, &cfg);
    assert!(short.interval_sec >= 1.0);
    assert!(short.max_frames <= 40);

    let standard = compute_frame_scan_plan(600, &cfg);
    assert!(standard.interval_sec > 10.0 && standard.interval_sec <= 30.0);
    assert_eq!(standard.max_frames, 40);

    let long = compute_frame_scan_plan(10_800, &cfg);
    assert!(long.interval_sec >= 15.0);
    assert_eq!(long.max_frames, 40);

    let unknown = compute_frame_scan_plan(0, &cfg);
    assert!(unknown.interval_sec >= 1.0);
    assert_eq!(unknown.max_frames, 40);
}

#[test]
fn build_ffmpeg_scan_args_and_parsers_handle_showinfo_and_progress() {
    let plan = compute_frame_scan_plan(120, &YtFrameScanConfig::default());
    let args = build_ffmpeg_scan_args(
        Path::new("C:\\cache\\video.mp4"),
        Path::new("C:\\cache\\frames"),
        &plan,
    );

    let vf_idx = args
        .iter()
        .position(|a| a == "-vf")
        .expect("ffmpeg scan must specify -vf filtergraph");
    assert!(args[vf_idx + 1].contains("select="));
    assert!(args[vf_idx + 1].contains("isnan(prev_selected_t)"));
    assert!(args[vf_idx + 1].contains("showinfo"));
    assert!(args.iter().any(|a| a == "-fps_mode"));
    assert!(args.iter().any(|a| a == "-frames:v"));
    assert!(args.iter().any(|a| a == "-progress"));

    assert_eq!(
        parse_ffmpeg_showinfo_pts_time(
            "[Parsed_showinfo_2 @ 0x1] n: 4 pts: 1234 pts_time:12.345 pos: 100"
        ),
        Some(12.345)
    );
    assert_eq!(parse_ffmpeg_showinfo_pts_time("unrelated line"), None);

    assert_eq!(
        parse_ffmpeg_progress_out_time_sec("out_time_us=5000000"),
        Some(5.0)
    );
    assert_eq!(
        parse_ffmpeg_progress_out_time_sec("out_time_ms=2500000"),
        Some(2.5)
    );
    assert_eq!(parse_ffmpeg_progress_out_time_sec("out_time_us=N/A"), None);
}

#[tokio::test]
async fn prepare_video_session_orchestrates_download_captions_scan_deletes_video_and_cleans_on_drop()
 {
    let cache_root = make_temp_dir("mig-prepare-ok");
    let runner = PipelineMockRunner {
        mode: MockPipelineMode::Success,
        metadata_json: r#"{
            "id": "dQw4w9WgXcQ",
            "title": "Museum Restoration",
            "description": "How we clean artifacts",
            "duration": 30,
            "subtitles": { "en": [{ "ext": "vtt" }] }
        }"#
        .to_string(),
        calls: Arc::new(Mutex::new(Vec::new())),
    };
    let disk = FixedDiskChecker {
        available_bytes: 2 * 1024 * 1024 * 1024,
    };
    let events = Arc::new(Mutex::new(Vec::<YtPrepareProgress>::new()));
    let events_cb = Arc::clone(&events);

    let session_root;
    {
        let prepared = prepare_video_session(
            &runner,
            &disk,
            &cache_root,
            "https://youtu.be/dQw4w9WgXcQ",
            YtPrepareOptions {
                on_progress: Some(Arc::new(move |ev| {
                    events_cb.lock().expect("lock events").push(ev);
                })),
                ..YtPrepareOptions::default()
            },
        )
        .await
        .expect("prepare_video_session must succeed");

        session_root = prepared.session_root_dir().to_path_buf();
        assert_eq!(prepared.metadata.id, "dQw4w9WgXcQ");
        assert_eq!(prepared.transcript.source, YtTranscriptSource::Captions);
        assert_eq!(prepared.transcript.full_text, "Museum restoration guide");
        assert_eq!(prepared.frames.len(), 3);
        assert!((prepared.frames[0].timestamp_sec - 1.0).abs() < 1e-3);
        assert!((prepared.frames[1].timestamp_sec - 12.5).abs() < 1e-3);
        assert_eq!(
            (prepared.frames[0].width, prepared.frames[0].height),
            (16, 9)
        );
        assert!(
            !session_root.join("media").join("video.mp4").exists(),
            "downloaded raw video file must be deleted immediately after frame scanning"
        );
        assert!(prepared.frames[0].path.exists());
    }

    assert!(
        !session_root.exists(),
        "dropping YtPreparedSession must delete the entire UUID temp session directory"
    );

    let recorded = events.lock().expect("lock events");
    assert!(
        recorded
            .iter()
            .any(|e| e.stage == YtPrepareStage::DownloadingVideo)
    );
    assert!(
        recorded
            .iter()
            .any(|e| e.stage == YtPrepareStage::ExtractingContext)
    );
    assert!(
        recorded
            .iter()
            .any(|e| e.stage == YtPrepareStage::ScanningFrames)
    );
    for pair in recorded.windows(2) {
        assert!(
            pair[1].progress + 1e-5 >= pair[0].progress,
            "overall prepare progress must be monotonic: {:?}",
            *recorded
        );
    }

    let _ = fs::remove_dir_all(&cache_root);
}

#[tokio::test]
async fn prepare_video_session_recovers_from_caption_http_429_rate_limit() {
    let cache_root = make_temp_dir("mig-prepare-cap-429");
    let calls = Arc::new(Mutex::new(Vec::new()));
    let runner = PipelineMockRunner {
        mode: MockPipelineMode::CaptionRateLimited,
        metadata_json: r#"{
            "id": "dQw4w9WgXcQ",
            "title": "Museum Gallery",
            "description": "Gallery walkthrough",
            "duration": 30,
            "automatic_captions": {
                "en": [{ "ext": "vtt" }],
                "en-US": [{ "ext": "vtt" }],
                "en-orig": [{ "ext": "vtt" }],
                "id": [{ "ext": "vtt" }]
            }
        }"#
        .to_string(),
        calls: Arc::clone(&calls),
    };
    let disk = FixedDiskChecker {
        available_bytes: 2 * 1024 * 1024 * 1024,
    };

    let prepared = prepare_video_session(
        &runner,
        &disk,
        &cache_root,
        "https://youtu.be/dQw4w9WgXcQ",
        YtPrepareOptions::default(),
    )
    .await
    .expect("HTTP 429 on optional captions must not abort video download/frame scan");

    assert_eq!(prepared.transcript.source, YtTranscriptSource::None);
    assert!(prepared.transcript.full_text.is_empty());
    assert_eq!(prepared.frames.len(), 3);
    assert!(
        !prepared
            .session_root_dir()
            .join("media")
            .join("video.mp4")
            .exists(),
        "raw video must still be deleted after frame scan"
    );

    let recorded = calls.lock().expect("lock calls");
    let caption_call = recorded
        .iter()
        .find(|(kind, args)| {
            *kind == SidecarKind::YtDlp && args.iter().any(|a| a == "--write-subs")
        })
        .expect("must invoke separate caption fetch");
    let lang_idx = caption_call
        .1
        .iter()
        .position(|a| a == "--sub-langs")
        .expect("caption call must pass --sub-langs");
    assert_eq!(
        caption_call.1.get(lang_idx + 1).map(String::as_str),
        Some("id"),
        "caption fetch must target exactly 1 concrete language matching preferred_languages"
    );

    drop(prepared);
    let _ = fs::remove_dir_all(&cache_root);
}

#[tokio::test]
async fn prepare_video_session_cleans_session_on_cancel_zero_frames_or_disk_error() {
    let cache_root = make_temp_dir("mig-prepare-errors");
    let metadata_json = r#"{"id":"dQw4w9WgXcQ","title":"Test","duration":30}"#.to_string();
    let ok_disk = FixedDiskChecker {
        available_bytes: 2 * 1024 * 1024 * 1024,
    };

    // 1. Pre-cancelled token
    let cancel = CancellationToken::new();
    cancel.cancel();
    let ok_runner = PipelineMockRunner {
        mode: MockPipelineMode::Success,
        metadata_json: metadata_json.clone(),
        calls: Arc::new(Mutex::new(Vec::new())),
    };
    let err = prepare_video_session(
        &ok_runner,
        &ok_disk,
        &cache_root,
        "https://youtu.be/dQw4w9WgXcQ",
        YtPrepareOptions {
            cancel,
            ..YtPrepareOptions::default()
        },
    )
    .await
    .expect_err("cancelled job must return ErrCancelled");
    assert_eq!(err, AppError::ErrCancelled);

    // 2. Insufficient disk space
    let low_disk = FixedDiskChecker {
        available_bytes: 10 * 1024 * 1024,
    };
    let disk_err = prepare_video_session(
        &ok_runner,
        &low_disk,
        &cache_root,
        "https://youtu.be/dQw4w9WgXcQ",
        YtPrepareOptions::default(),
    )
    .await
    .expect_err("low disk space must return ErrDiskSpace");
    assert!(matches!(disk_err, AppError::ErrDiskSpace { .. }));

    // 3. Zero frames emitted by ffmpeg
    let zero_runner = PipelineMockRunner {
        mode: MockPipelineMode::ZeroFrames,
        metadata_json: metadata_json.clone(),
        calls: Arc::new(Mutex::new(Vec::new())),
    };
    let zero_err = prepare_video_session(
        &zero_runner,
        &ok_disk,
        &cache_root,
        "https://youtu.be/dQw4w9WgXcQ",
        YtPrepareOptions::default(),
    )
    .await
    .expect_err("0-frame scan must fail with typed error");
    assert!(matches!(zero_err, AppError::ErrImageDecode(_)));

    // 4. Non-LGPL GPL ffmpeg banner rejected
    let gpl_runner = PipelineMockRunner {
        mode: MockPipelineMode::GplFfmpeg,
        metadata_json,
        calls: Arc::new(Mutex::new(Vec::new())),
    };
    let gpl_err = prepare_video_session(
        &gpl_runner,
        &ok_disk,
        &cache_root,
        "https://youtu.be/dQw4w9WgXcQ",
        YtPrepareOptions::default(),
    )
    .await
    .expect_err("GPL ffmpeg must be refused");
    assert!(matches!(gpl_err, AppError::ErrValidation(_)));

    let sessions_dir = cache_root.join(YT_SESSIONS_SUBDIR);
    if sessions_dir.exists() {
        let remaining: Vec<_> = fs::read_dir(&sessions_dir)
            .expect("read yt_sessions")
            .collect();
        assert!(
            remaining.is_empty(),
            "zero leftover session dirs may remain after cancel/error, found {}",
            remaining.len()
        );
    }

    let _ = fs::remove_dir_all(&cache_root);
}

struct DirectFfmpegRunner {
    ffmpeg_path: PathBuf,
}

impl YtSidecarRunner for DirectFfmpegRunner {
    fn run_ytdlp<'a>(
        &'a self,
        _args: &'a [String],
    ) -> Pin<Box<dyn Future<Output = Result<SidecarOutput, AppError>> + Send + 'a>> {
        Box::pin(async { Err(AppError::ErrValidation("not used".to_string())) })
    }

    fn run_sidecar<'a>(
        &'a self,
        kind: SidecarKind,
        args: &'a [String],
        options: SidecarRunOptions,
    ) -> Pin<Box<dyn Future<Output = Result<SidecarOutput, AppError>> + Send + 'a>> {
        let ffmpeg_path = self.ffmpeg_path.clone();
        let args_owned = args.to_vec();
        Box::pin(async move {
            if kind != SidecarKind::Ffmpeg {
                return Err(AppError::ErrValidation("only ffmpeg supported".to_string()));
            }
            tokio::task::spawn_blocking(move || {
                run_binary_with_options(&ffmpeg_path, &args_owned, options)
            })
            .await
            .map_err(|err| AppError::ErrYtUnavailable(format!("join error: {err}")))?
        })
    }
}

#[tokio::test]
async fn real_bundled_lgpl_ffmpeg_scans_synthetic_video_offline() {
    let ffmpeg_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("binaries")
        .join("ffmpeg-x86_64-pc-windows-msvc.exe");
    if !ffmpeg_path.is_file() {
        return;
    }

    let temp_dir = make_temp_dir("mig-real-ffmpeg-scan");
    let video_path = temp_dir.join("synthetic.mp4");
    let frames_dir = temp_dir.join("frames");
    fs::create_dir_all(&frames_dir).expect("create frames dir");

    // Generate a tiny 3-second static+moving test video 100% offline using LGPL lavfi + mpeg4.
    let gen_args = vec![
        "-y".to_string(),
        "-f".to_string(),
        "lavfi".to_string(),
        "-i".to_string(),
        "testsrc2=size=320x180:rate=10:duration=3".to_string(),
        "-c:v".to_string(),
        "mpeg4".to_string(),
        "-q:v".to_string(),
        "5".to_string(),
        video_path.to_string_lossy().into_owned(),
    ];
    let gen_out = run_binary_with_options(&ffmpeg_path, &gen_args, SidecarRunOptions::default())
        .expect("generate synthetic video");
    assert_eq!(
        gen_out.exit_code, 0,
        "ffmpeg synthetic video gen failed: {}",
        gen_out.stderr
    );

    let runner = DirectFfmpegRunner { ffmpeg_path };
    let frames = scan_video_frames(
        &runner,
        &video_path,
        &frames_dir,
        3,
        &YtFrameScanConfig::default(),
        CancellationToken::new(),
        None,
    )
    .await
    .expect("real bundled LGPL ffmpeg scan must succeed");

    assert!(
        !frames.is_empty() && frames.len() <= 40,
        "expected 1..=40 scanned frames, got {}",
        frames.len()
    );
    assert_eq!((frames[0].width, frames[0].height), (320, 180));
    assert!(frames[0].path.exists());

    let _ = fs::remove_dir_all(&temp_dir);
}

#[test]
fn local_video_extension_and_manual_takes_validation_enforces_constraints() {
    assert!(is_supported_local_video_extension(Path::new("clip.mp4")));
    assert!(is_supported_local_video_extension(Path::new("CLIP.MKV")));
    assert!(is_supported_local_video_extension(Path::new("demo.webm")));
    assert!(is_supported_local_video_extension(Path::new("movie.mov")));
    assert!(!is_supported_local_video_extension(Path::new("photo.png")));
    assert!(!is_supported_local_video_extension(Path::new("notes.txt")));

    let parsed = parse_ffmpeg_probe_output(
        "Input #0, mov,mp4,m4a,3gp,3g2,mj2, from 'sample.mp4':\n  Duration: 00:02:15.50, start: 0.000000\n  Stream #0:0[0x1]: Video: h264 (High), yuv420p, 1920x1080 [SAR 1:1], 30 fps\n",
    )
    .expect("valid ffmpeg stderr must parse");
    assert!((parsed.duration_sec - 135.5).abs() < 0.05);
    assert_eq!((parsed.width, parsed.height), (1920, 1080));
    assert_eq!(parsed.codec, "h264");

    assert!(parse_ffmpeg_probe_output("Invalid data found when processing input").is_err());

    let ok_takes = validate_manual_take_timestamps(&[1.2, 5.0, 10.5, 15.0, 20.0, 25.0])
        .expect("6 takes allowed");
    assert_eq!(ok_takes.len(), YT_MAX_MANUAL_TAKES);

    assert!(
        validate_manual_take_timestamps(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0]).is_err(),
        "7th take must be rejected"
    );
    assert!(validate_manual_take_timestamps(&[-0.5]).is_err());
    assert!(validate_manual_take_timestamps(&[f64::NAN]).is_err());
}

#[test]
fn validate_yt_analyze_payload_accepts_local_video_and_caps_takes_at_6() {
    let mut opts = Map::new();
    opts.insert(
        "local_video_path".to_string(),
        Value::String("C:/cache/yt_sessions/abc/media/local_source.mp4".to_string()),
    );
    opts.insert(
        "session_id".to_string(),
        Value::String("session-123".to_string()),
    );
    opts.insert(
        "manual_take_timestamps".to_string(),
        Value::Array(vec![Value::from(1.5), Value::from(4.2)]),
    );
    let payload = JobPayload {
        inputs: vec!["C:/cache/yt_sessions/abc/media/local_source.mp4".to_string()],
        output_dir: None,
        options: opts.clone(),
    };
    validate_yt_analyze_payload(&payload).expect("local video payload with 2 takes must validate");

    let mut too_many = opts;
    too_many.insert(
        "manual_take_timestamps".to_string(),
        Value::Array((0..7).map(|n| Value::from(n as f64)).collect()),
    );
    let bad_payload = JobPayload {
        inputs: vec!["C:/cache/yt_sessions/abc/media/local_source.mp4".to_string()],
        output_dir: None,
        options: too_many,
    };
    assert!(matches!(
        validate_yt_analyze_payload(&bad_payload),
        Err(AppError::ErrValidation(_))
    ));
}

#[tokio::test]
async fn local_video_staging_max_6_takes_priority_handoff_and_auto_cleanup() {
    let ffmpeg_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("binaries")
        .join("ffmpeg-x86_64-pc-windows-msvc.exe");
    if !ffmpeg_path.is_file() {
        return;
    }

    let source_dir = make_temp_dir("mig-local-video-src");
    let cache_root = make_temp_dir("mig-local-video-cache");
    let source_video = source_dir.join("creator_clip.mp4");

    let gen_args = vec![
        "-y".to_string(),
        "-f".to_string(),
        "lavfi".to_string(),
        "-i".to_string(),
        "testsrc2=size=320x180:rate=10:duration=4".to_string(),
        "-c:v".to_string(),
        "mpeg4".to_string(),
        "-q:v".to_string(),
        "5".to_string(),
        source_video.to_string_lossy().into_owned(),
    ];
    let gen_out = run_binary_with_options(&ffmpeg_path, &gen_args, SidecarRunOptions::default())
        .expect("generate synthetic local video");
    assert_eq!(
        gen_out.exit_code, 0,
        "ffmpeg gen failed: {}",
        gen_out.stderr
    );
    let original_bytes = fs::read(&source_video).expect("read original source video");

    let runner = DirectFfmpegRunner { ffmpeg_path };
    let disk = FixedDiskChecker {
        available_bytes: 2 * 1024 * 1024 * 1024,
    };
    let store = YtSessionStore::default();
    let cancel = CancellationToken::new();

    // Unsupported extension rejected without leaving cache artifacts.
    let bad_path = source_dir.join("not_video.txt");
    fs::write(&bad_path, b"hello").expect("write txt");
    assert!(matches!(
        prepare_local_video(&runner, &disk, &cache_root, &store, &bad_path, &cancel).await,
        Err(AppError::ErrValidation(_))
    ));

    // Valid local video staged into isolated $APPCACHE/yt_sessions/<uuid>/.
    let staged = prepare_local_video(&runner, &disk, &cache_root, &store, &source_video, &cancel)
        .await
        .expect("prepare_local_video must succeed");
    assert_eq!(staged.file_name, "creator_clip.mp4");
    assert_eq!((staged.width, staged.height), (320, 180));
    assert!(staged.duration_sec >= 3.0);
    let staged_file = PathBuf::from(&staged.staged_video_path);
    assert!(staged_file.exists());
    assert!(staged_file.starts_with(cache_root.join(YT_SESSIONS_SUBDIR)));

    // Capture 6 timeline takes, verify 7th is rejected, remove one, capture replacement.
    let mut takes = Vec::new();
    for i in 0..YT_MAX_MANUAL_TAKES {
        let ts = 0.4 + (i as f64) * 0.5;
        let take = capture_timeline_take(&runner, &store, &staged.session_id, ts, &cancel)
            .await
            .expect("capture take within limit");
        assert!(Path::new(&take.preview_path).exists());
        takes.push(take);
    }
    assert!(matches!(
        capture_timeline_take(&runner, &store, &staged.session_id, 3.5, &cancel).await,
        Err(AppError::ErrValidation(_))
    ));

    let removed_take = takes.pop().expect("pop 6th take");
    assert!(
        remove_timeline_take(&store, &staged.session_id, &removed_take.take_id)
            .expect("remove take")
    );
    assert!(!Path::new(&removed_take.preview_path).exists());

    let replacement = capture_timeline_take(&runner, &store, &staged.session_id, 3.2, &cancel)
        .await
        .expect("6th take succeeds again after removing one");
    takes.push(replacement);

    // Prepare local session for process 4 -> priority takes prepended + cached video deleted + session dir cleaned on Drop.
    let session_root;
    {
        let entry = store
            .take_staged(&staged.session_id)
            .expect("staged session must be in store");
        let requested_ts: Vec<f64> = takes.iter().map(|t| t.timestamp_sec).collect();
        let prepared = prepare_local_video_session(
            &runner,
            entry,
            &requested_ts,
            &YtFrameScanConfig::default(),
            cancel.clone(),
            None,
        )
        .await
        .expect("prepare_local_video_session must succeed");

        session_root = prepared.session_root_dir().to_path_buf();
        assert!(
            !staged_file.exists(),
            "cached staged video must be deleted after scan"
        );
        let manual_count = prepared.frames.iter().filter(|f| f.is_manual_take).count();
        assert_eq!(manual_count, YT_MAX_MANUAL_TAKES);
        assert!(prepared.frames[0].is_manual_take);
    }

    assert!(
        !session_root.exists(),
        "dropping YtPreparedSession must delete entire UUID temp dir"
    );

    // User's original local video file must remain untouched!
    assert!(source_video.exists());
    assert_eq!(
        fs::read(&source_video).expect("re-read source video"),
        original_bytes
    );

    // Also test explicit discard_staged_session cleanup.
    let staged2 = prepare_local_video(&runner, &disk, &cache_root, &store, &source_video, &cancel)
        .await
        .expect("second prepare_local_video");
    let staged2_dir = cache_root
        .join(YT_SESSIONS_SUBDIR)
        .join(&staged2.session_id);
    assert!(staged2_dir.exists());
    let freed = discard_staged_session(&store, &staged2.session_id).expect("discard staged");
    assert!(freed > 0);
    assert!(!staged2_dir.exists());
    assert!(
        source_video.exists(),
        "discard must never touch user's original source file"
    );

    let _ = fs::remove_dir_all(&source_dir);
    let _ = fs::remove_dir_all(&cache_root);
}

#[tokio::test]
async fn prepare_youtube_video_preview_downloads_video_only_supports_cancel_and_reuses_in_process4()
{
    let cache_root = make_temp_dir("mig-yt-preview-stage");
    let calls = Arc::new(Mutex::new(Vec::new()));
    let runner = PipelineMockRunner {
        mode: MockPipelineMode::Success,
        metadata_json: r#"{
            "id": "dQw4w9WgXcQ",
            "title": "Museum Preview Demo",
            "description": "Guided tour",
            "duration": 45,
            "subtitles": { "en": [{ "ext": "vtt" }] }
        }"#
        .to_string(),
        calls: Arc::clone(&calls),
    };
    let disk = FixedDiskChecker {
        available_bytes: 2 * 1024 * 1024 * 1024,
    };
    let store = YtSessionStore::default();

    // Verify begin_preview_download cancels prior token and cancel_preview_download works.
    let (_seq1, tok1) = store.begin_preview_download();
    let (seq2, tok2) = store.begin_preview_download();
    assert!(
        tok1.is_cancelled(),
        "starting a new download must cancel prior token"
    );
    assert!(!tok2.is_cancelled());
    assert!(store.cancel_preview_download());
    assert!(tok2.is_cancelled());
    store.finish_preview_download(seq2);

    // Pre-cancelled download returns ErrCancelled with zero leftover session dirs.
    let cancelled = CancellationToken::new();
    cancelled.cancel();
    let cancel_err = prepare_youtube_video_preview(
        &runner,
        &disk,
        &cache_root,
        &store,
        "https://youtu.be/dQw4w9WgXcQ",
        &cancelled,
        None,
    )
    .await
    .expect_err("cancelled preview download must fail with ErrCancelled");
    assert_eq!(cancel_err, AppError::ErrCancelled);

    // Successful Step 1 YouTube preview download (video-only, no --write-subs).
    let progress_log = Arc::new(Mutex::new(Vec::<f32>::new()));
    let progress_cb = Arc::clone(&progress_log);
    let active_cancel = CancellationToken::new();
    let staged = prepare_youtube_video_preview(
        &runner,
        &disk,
        &cache_root,
        &store,
        "https://youtu.be/dQw4w9WgXcQ",
        &active_cancel,
        Some(Arc::new(move |p| {
            progress_cb.lock().expect("lock progress").push(p);
        })),
    )
    .await
    .expect("prepare_youtube_video_preview must succeed");

    assert_eq!(staged.file_name, "Museum Preview Demo");
    assert!(Path::new(&staged.staged_video_path).exists());
    assert!(
        !progress_log.lock().expect("lock progress").is_empty(),
        "preview download must emit progress"
    );

    // Confirm Step 1 preview download NEVER bundled --write-subs or --write-auto-subs.
    {
        let recorded = calls.lock().expect("lock calls");
        let has_subs_flag = recorded.iter().any(|(kind, args)| {
            *kind == SidecarKind::YtDlp
                && args
                    .iter()
                    .any(|a| a == "--write-subs" || a == "--write-auto-subs")
        });
        assert!(
            !has_subs_flag,
            "yt_prepare_youtube_video must keep captions strictly decoupled"
        );
    }

    // Reuse staged YouTube session in process 4 -> fetches captions separately and auto-cleans on Drop.
    let session_root;
    {
        let entry = store
            .take_staged(&staged.session_id)
            .expect("staged YouTube preview session must exist in store");
        let prepared = prepare_local_video_session(
            &runner,
            entry,
            &[],
            &YtFrameScanConfig::default(),
            CancellationToken::new(),
            None,
        )
        .await
        .expect("reusing staged YouTube session must succeed");
        session_root = prepared.session_root_dir().to_path_buf();
        assert_eq!(prepared.transcript.source, YtTranscriptSource::Captions);
        assert!(
            !Path::new(&staged.staged_video_path).exists(),
            "cached YouTube video must be deleted after frame scan"
        );
    }
    assert!(
        !session_root.exists(),
        "dropping YtPreparedSession must clean entire UUID temp dir"
    );

    let _ = fs::remove_dir_all(&cache_root);
}
