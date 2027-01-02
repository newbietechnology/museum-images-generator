import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import ThumbnailPage from "../../routes/thumbnail/+page.svelte";
import { setLocale } from "$lib/paraglide/runtime";
import { jobsStore } from "$lib/stores/jobs.svelte";
import { modelsStore } from "$lib/stores/models.svelte";
import { settingsStore } from "$lib/stores/settings.svelte";
import {
  JOB_PROGRESS_EVENT,
  type JobProgressEvent,
  type ModelInfo,
} from "$lib/types/ipc";
import type { YtMetadata } from "$lib/types/thumbnail";
import {
  emitMockTauriEvent,
  mockInvoke,
  mockIsTauri,
  mockOpenDialog,
  mockSaveDialog,
  resetTauriMocks,
} from "../tauri-mocks";

const SAMPLE_METADATA: YtMetadata = {
  id: "dQw4w9WgXcQ",
  title: "Inside the Modern Museum Restoration Lab",
  description: "Behind-the-scenes walkthrough of conservation.",
  duration_sec: 754,
  chapters: [
    { title: "Intro", start_time_sec: 0, end_time_sec: 120 },
    { title: "Restoration", start_time_sec: 120, end_time_sec: 754 },
  ],
  captions_available: true,
  caption_languages: ["en", "id"],
  thumbnails: [
    {
      quality: "maxres",
      url: "https://i.ytimg.com/vi/dQw4w9WgXcQ/maxresdefault.jpg",
      width: 1280,
      height: 720,
    },
    {
      quality: "hq",
      url: "https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg",
      width: 480,
      height: 360,
    },
  ],
};

function makeModel(overrides: Partial<ModelInfo>): ModelInfo {
  return {
    id: "birefnet-lite",
    name: "BiRefNet-lite",
    version: "1.0.0",
    feature: "remove_bg",
    format: "onnx",
    license: "MIT",
    size_bytes: 180_000_000,
    sha256: "abc",
    url: "https://example.com/model.onnx",
    default: true,
    is_active_default: true,
    min_ram_mb: 2048,
    status: "installed",
    installed_path: "C:\\models\\birefnet-lite.onnx",
    bytes_on_disk: 180_000_000,
    ...overrides,
  };
}

const SAMPLE_YT_PREVIEW = {
  session_id: "sess-yt-preview-1",
  staged_video_path: "C:\\cache\\yt_sessions\\sess-yt-preview-1\\media\\video.mp4",
  duration_sec: 754,
  width: 1280,
  height: 720,
  codec: "h264",
  file_name: "Inside the Modern Museum Restoration Lab",
};

async function completeStep1YoutubeVideoEdit(url: string): Promise<void> {
  await fireEvent.input(screen.getByLabelText("YouTube Video URL"), {
    target: { value: url },
  });
  await fireEvent.click(screen.getByRole("button", { name: "Fetch Video" }));
  await waitFor(() => {
    expect(screen.getByTestId("video-edit-player")).toBeInTheDocument();
  });
  await fireEvent.click(screen.getByTestId("timeline-take-button"));
  await waitFor(() => {
    expect(screen.getAllByTestId("timeline-take-card")).toHaveLength(1);
  });
  await fireEvent.click(screen.getByRole("button", { name: "Continue" }));
}

describe("/thumbnail route", () => {
  let unsubscribeJobs: (() => void) | null = null;

  beforeEach(() => {
    resetTauriMocks();
    jobsStore.reset();
    modelsStore.reset();
    settingsStore.reset();
    void setLocale("en", { reload: false });
    mockIsTauri.mockReturnValue(true);
    unsubscribeJobs = jobsStore.subscribe();
  });

  afterEach(() => {
    unsubscribeJobs?.();
    unsubscribeJobs = null;
    jobsStore.reset();
    modelsStore.reset();
    settingsStore.reset();
  });

  it("defers URL validation until interaction, fetches metadata, and downloads official thumbnails", async () => {
    mockOpenDialog.mockResolvedValue("C:\\exports");
    mockInvoke.mockImplementation((cmd: string, args?: unknown) => {
      if (cmd === "yt_fetch_metadata") {
        return Promise.resolve(SAMPLE_METADATA);
      }
      if (cmd === "yt_prepare_youtube_video") {
        return Promise.resolve(SAMPLE_YT_PREVIEW);
      }
      if (cmd === "yt_download_official_thumbnail") {
        const req = args as { quality: string; outputDir: string };
        return Promise.resolve(
          `${req.outputDir}\\dQw4w9WgXcQ_${req.quality}.jpg`,
        );
      }
      return Promise.resolve(null);
    });

    render(ThumbnailPage);

    const urlInput = screen.getByLabelText("YouTube Video URL");
    expect(urlInput).toHaveAttribute("aria-invalid", "false");
    expect(urlInput).not.toHaveAttribute("aria-describedby");
    expect(screen.getByRole("note")).toHaveTextContent(
      /Temporary video files are deleted automatically/,
    );

    await fireEvent.input(urlInput, {
      target: { value: "https://vimeo.com/12345" },
    });
    await fireEvent.blur(urlInput);

    expect(urlInput).toHaveAttribute("aria-invalid", "true");
    expect(urlInput).toHaveAttribute("aria-describedby", "thumbnail-url-error");
    expect(
      screen.getByText(/Only YouTube links/),
    ).toBeInTheDocument();

    await fireEvent.input(urlInput, {
      target: { value: "https://youtu.be/dQw4w9WgXcQ" },
    });
    await fireEvent.click(screen.getByRole("button", { name: "Fetch Video" }));

    await waitFor(() => {
      expect(screen.getByTestId("thumbnail-video-metadata")).toBeInTheDocument();
    });

    expect(
      screen.getByText("Inside the Modern Museum Restoration Lab"),
    ).toBeInTheDocument();
    expect(
      within(screen.getByTestId("thumbnail-video-metadata")).getByText("12:34"),
    ).toBeInTheDocument();
    expect(screen.getByText("Captions available")).toBeInTheDocument();
    expect(screen.getByText("2 chapters")).toBeInTheDocument();

    await fireEvent.click(screen.getByRole("button", { name: /maxres/i }));

    await waitFor(() => {
      expect(screen.getByTestId("thumbnail-official-saved")).toHaveTextContent(
        "C:\\exports\\dQw4w9WgXcQ_maxres.jpg",
      );
    });
  });

  it("runs the full Paper stepper (process 1->4 -> result) with custom face, VLM fallback, atomic save, and Edit handoff", async () => {
    modelsStore.setModels([
      makeModel({
        id: "birefnet-lite",
        feature: "remove_bg",
        status: "not_installed",
        installed_path: null,
        bytes_on_disk: 0,
      }),
      makeModel({
        id: "smolvlm-500m",
        name: "SmolVLM-500M",
        feature: "yt_context_vlm",
        format: "gguf",
        status: "not_installed",
        installed_path: null,
        bytes_on_disk: 0,
      }),
    ]);

    let capturedEnqueueArgs: unknown = null;
    mockOpenDialog.mockResolvedValue(["C:\\faces\\creator.png"]);
    mockSaveDialog.mockResolvedValue("C:\\exports\\thumb-1.jpg");
    mockInvoke.mockImplementation((cmd: string, args?: unknown) => {
      if (cmd === "yt_fetch_metadata") {
        return Promise.resolve(SAMPLE_METADATA);
      }
      if (cmd === "yt_prepare_youtube_video") {
        return Promise.resolve(SAMPLE_YT_PREVIEW);
      }
      if (cmd === "yt_capture_timeline_take") {
        return Promise.resolve({
          take_id: "take-yt-1",
          timestamp_sec: 0,
          preview_path: "C:\\cache\\yt_sessions\\sess-yt-preview-1\\frames\\take_1.jpg",
        });
      }
      if (cmd === "yt_cancel_preview_download") {
        return Promise.resolve(false);
      }
      if (cmd === "get_image_info") {
        return Promise.resolve({
          width: 800,
          height: 800,
          format: "png",
          size_bytes: 245_000,
          has_alpha: false,
          preview_path: "C:\\faces\\creator.png",
        });
      }
      if (cmd === "enqueue_job") {
        capturedEnqueueArgs = args;
        return Promise.resolve({ job_id: "yt-job-1" });
      }
      if (cmd === "save_images") {
        const req = args as {
          target: { mode: string; destination_path?: string; destination_dir?: string };
        };
        const dest =
          req.target.mode === "single_file"
            ? (req.target.destination_path ?? "")
            : (req.target.destination_dir ?? "");
        return Promise.resolve({
          saved_count: req.target.mode === "directory" ? 2 : 1,
          saved_paths: [dest],
          destination: dest,
          failures: [],
        });
      }
      return Promise.resolve(null);
    });

    render(ThumbnailPage);

    // process 1: Continue before Fetch & Take is blocked with inline warning
    await fireEvent.input(screen.getByLabelText("YouTube Video URL"), {
      target: { value: "https://www.youtube.com/watch?v=dQw4w9WgXcQ" },
    });
    await fireEvent.click(screen.getByRole("button", { name: "Continue" }));
    expect(screen.getByTestId("video-edit-continue-warning")).toBeInTheDocument();

    // Fetch Video -> auto-downloads preview <video> -> Continue still blocked until >=1 take
    await fireEvent.click(screen.getByRole("button", { name: "Fetch Video" }));
    await waitFor(() => {
      expect(screen.getByTestId("video-edit-player")).toBeInTheDocument();
    });
    await fireEvent.click(screen.getByRole("button", { name: "Continue" }));
    expect(screen.getByTestId("video-edit-continue-warning")).toHaveTextContent(
      /Capture at least 1 frame/i,
    );

    // Capture 1 take -> Continue advances to Step 2
    await fireEvent.click(screen.getByTestId("timeline-take-button"));
    await waitFor(() => {
      expect(screen.getAllByTestId("timeline-take-card")).toHaveLength(1);
    });
    await fireEvent.click(screen.getByRole("button", { name: "Continue" }));

    // process 2: Custom Face (optional) + BiRefNet-lite non-blocking banner
    await waitFor(() => {
      expect(
        screen.getByText("Add Your Custom Face (Optional)"),
      ).toBeInTheDocument();
    });
    expect(screen.getByTestId("model-required-banner")).toBeInTheDocument();

    await fireEvent.click(screen.getByRole("button", { name: "Pick Files" }));
    await waitFor(() => {
      expect(screen.getByTestId("thumbnail-face-preview")).toBeInTheDocument();
    });
    await fireEvent.click(screen.getByRole("button", { name: "Continue" }));

    // process 3: Custom Instructions + Output Count (1..10) + VLM fallback banner
    await waitFor(() => {
      expect(
        screen.getByTestId("thumbnail-vlm-fallback-banner"),
      ).toBeInTheDocument();
    });
    await fireEvent.input(
      screen.getByPlaceholderText(/Describe desired style/),
      { target: { value: "High contrast museum reveal" } },
    );
    await fireEvent.click(
      screen.getByRole("button", { name: "Increase thumbnail count" }),
    );
    expect(screen.getByTestId("thumbnail-output-count-value")).toHaveTextContent(
      "6",
    );

    await fireEvent.click(
      screen.getByRole("button", { name: "Generate Thumbnail" }),
    );

    // process 4: Analyzing progress & stage transitions
    await waitFor(() => {
      expect(screen.getByText("Analyzing Your Video")).toBeInTheDocument();
    });
    expect(capturedEnqueueArgs).toEqual({
      kind: "yt_analyze",
      payload: {
        inputs: ["https://www.youtube.com/watch?v=dQw4w9WgXcQ"],
        options: {
          url: "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
          session_id: "sess-yt-preview-1",
          manual_take_timestamps: [0],
          face_path: "C:\\faces\\creator.png",
          instructions: "High contrast museum reveal",
          output_count: 6,
          video_id: "dQw4w9WgXcQ",
        },
      },
    });

    const runningEvent: JobProgressEvent = {
      job_id: "yt-job-1",
      kind: "yt_analyze",
      status: "running",
      progress: 0.45,
      message_key: "job_yt_scanning_frames",
      item_index: 0,
      item_total: 1,
    };
    emitMockTauriEvent(JOB_PROGRESS_EVENT, runningEvent);

    await waitFor(() => {
      expect(screen.getByTestId("thumbnail-analyze-percent")).toHaveTextContent(
        "45%",
      );
      expect(screen.getByTestId("thumbnail-analyze-stage")).toHaveTextContent(
        "Scanning candidate video frames…",
      );
    });

    const completedEvent: JobProgressEvent = {
      job_id: "yt-job-1",
      kind: "yt_analyze",
      status: "completed",
      progress: 1,
      message_key: "job_yt_rendering_variants",
      item_index: 1,
      item_total: 1,
      result: {
        session_id: "session-42",
        used_vlm_fallback: true,
        items: [
          {
            id: "concept-1",
            title: "Lost Painting Uncovered",
            output_path: "C:\\cache\\concept-1.jpg",
            width: 1280,
            height: 720,
            size_bytes: 512_000,
            aspect_ratio: "16:9",
          },
          {
            id: "concept-2",
            title: "Inside the Vault",
            output_path: "C:\\cache\\concept-2.jpg",
            width: 1280,
            height: 720,
            size_bytes: 490_000,
            aspect_ratio: "16:9",
          },
        ],
      },
    };
    emitMockTauriEvent(JOB_PROGRESS_EVENT, completedEvent);

    // result: Rendered grid + Save File + Edit handoff + Start Over
    await waitFor(() => {
      expect(screen.getByText("Generated Thumbnails (2)")).toBeInTheDocument();
    });
    expect(screen.getAllByTestId("thumbnail-result-card")).toHaveLength(2);

    const saveButtons = screen.getAllByRole("button", { name: "Save File" });
    await fireEvent.click(saveButtons[0]);

    await waitFor(() => {
      expect(screen.getByTestId("thumbnail-save-success")).toHaveTextContent(
        "C:\\exports\\thumb-1.jpg",
      );
    });

    const editButtons = screen.getAllByRole("button", { name: "Edit" });
    await fireEvent.click(editButtons[0]);

    await waitFor(() => {
      expect(screen.getByTestId("thumbnail-composer")).toBeInTheDocument();
    });
    expect(screen.getByTestId("thumbnail-composer-stage")).toHaveAttribute(
      "data-aspect-ratio",
      "16:9",
    );

    await fireEvent.click(
      screen.getByRole("button", { name: "Back to Results" }),
    );
    await waitFor(() => {
      expect(screen.getByText("Generated Thumbnails (2)")).toBeInTheDocument();
    });

    await fireEvent.click(screen.getByRole("button", { name: "Start Over" }));
    await waitFor(() => {
      expect(screen.getByLabelText("YouTube Video URL")).toHaveValue("");
    });
  });

  it("cancels analysis via Escape and returns to Step 3 with inputs preserved", async () => {
    mockInvoke.mockImplementation((cmd: string) => {
      if (cmd === "yt_fetch_metadata") {
        return Promise.resolve(SAMPLE_METADATA);
      }
      if (cmd === "yt_prepare_youtube_video") {
        return Promise.resolve(SAMPLE_YT_PREVIEW);
      }
      if (cmd === "yt_capture_timeline_take") {
        return Promise.resolve({
          take_id: "take-yt-cancel-1",
          timestamp_sec: 0,
          preview_path: "C:\\cache\\yt_sessions\\sess-yt-preview-1\\frames\\take_1.jpg",
        });
      }
      if (cmd === "enqueue_job") {
        return Promise.resolve({ job_id: "yt-job-cancel" });
      }
      if (cmd === "cancel_job") {
        return Promise.resolve(true);
      }
      return Promise.resolve(null);
    });

    render(ThumbnailPage);

    await completeStep1YoutubeVideoEdit("https://youtu.be/dQw4w9WgXcQ");

    await waitFor(() => {
      expect(screen.getByRole("button", { name: "Skip" })).toBeInTheDocument();
    });
    await fireEvent.click(screen.getByRole("button", { name: "Skip" }));

    await fireEvent.input(
      screen.getByPlaceholderText(/Describe desired style/),
      { target: { value: "Dramatic gallery lighting" } },
    );
    await fireEvent.click(
      screen.getByRole("button", { name: "Generate Thumbnail" }),
    );

    await waitFor(() => {
      expect(screen.getByText("Analyzing Your Video")).toBeInTheDocument();
    });

    await fireEvent.keyDown(window, { key: "Escape" });

    emitMockTauriEvent(JOB_PROGRESS_EVENT, {
      job_id: "yt-job-cancel",
      kind: "yt_analyze",
      status: "cancelled",
      progress: 0.2,
      message_key: "common_job_cancelled",
      item_index: 0,
      item_total: 1,
    } satisfies JobProgressEvent);

    await waitFor(() => {
      expect(
        screen.getByPlaceholderText(/Describe desired style/),
      ).toHaveValue("Dramatic gallery lighting");
    });
  });

  it("shows localized error on failed analysis and recovers cleanly on Retry", async () => {
    let attempt = 0;
    mockInvoke.mockImplementation((cmd: string) => {
      if (cmd === "yt_fetch_metadata") {
        return Promise.resolve(SAMPLE_METADATA);
      }
      if (cmd === "yt_prepare_youtube_video") {
        return Promise.resolve(SAMPLE_YT_PREVIEW);
      }
      if (cmd === "yt_capture_timeline_take") {
        return Promise.resolve({
          take_id: "take-yt-retry-1",
          timestamp_sec: 0,
          preview_path: "C:\\cache\\yt_sessions\\sess-yt-preview-1\\frames\\take_1.jpg",
        });
      }
      if (cmd === "enqueue_job") {
        attempt += 1;
        return Promise.resolve({ job_id: `yt-job-retry-${attempt}` });
      }
      return Promise.resolve(null);
    });

    render(ThumbnailPage);

    await completeStep1YoutubeVideoEdit("https://youtu.be/dQw4w9WgXcQ");
    await waitFor(() => {
      expect(screen.getByRole("button", { name: "Skip" })).toBeInTheDocument();
    });
    await fireEvent.click(screen.getByRole("button", { name: "Skip" }));
    await fireEvent.click(
      screen.getByRole("button", { name: "Generate Thumbnail" }),
    );

    await waitFor(() => {
      expect(screen.getByText("Analyzing Your Video")).toBeInTheDocument();
    });

    emitMockTauriEvent(JOB_PROGRESS_EVENT, {
      job_id: "yt-job-retry-1",
      kind: "yt_analyze",
      status: "failed",
      progress: 0.3,
      message_key: "common_job_failed",
      item_index: 0,
      item_total: 1,
      error_code: "ErrYtUnavailable",
    } satisfies JobProgressEvent);

    await waitFor(() => {
      expect(screen.getByTestId("thumbnail-analyze-error")).toBeInTheDocument();
    });

    await fireEvent.click(screen.getByRole("button", { name: "Retry" }));

    await waitFor(() => {
      expect(screen.getByText("Analyzing Your Video")).toBeInTheDocument();
    });
    expect(screen.queryByTestId("thumbnail-analyze-error")).not.toBeInTheDocument();
  });
});
