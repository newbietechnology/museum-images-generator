import { fireEvent, render, screen } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import StepVideoEdit from "$lib/components/thumbnail/StepVideoEdit.svelte";
import * as m from "$lib/paraglide/messages";
import { setLocale } from "$lib/paraglide/runtime";
import type { LocalVideoSession, TimelineTake } from "$lib/types/thumbnail";

vi.mock("$lib/ipc/client", () => ({
  listenFileDrop: vi.fn(() => Promise.resolve(() => {})),
  pickFilesDialog: vi.fn(() => Promise.resolve([])),
}));

const sampleLocalVideo: LocalVideoSession = {
  session_id: "sess-local-1",
  staged_video_path: "C:\\cache\\yt_sessions\\sess-local-1\\media\\local_source.mp4",
  duration_sec: 120,
  width: 1920,
  height: 1080,
  codec: "h264",
  file_name: "museum_tour.mp4",
};

function makeTakes(count: number): TimelineTake[] {
  return Array.from({ length: count }, (_, idx) => ({
    take_id: `take-${idx + 1}`,
    timestamp_sec: (idx + 1) * 10,
    preview_path: `C:\\cache\\take_${idx + 1}.jpg`,
    preview_src: `http://asset.localhost/take_${idx + 1}.jpg`,
  }));
}

function baseProps(overrides: Record<string, unknown> = {}) {
  return {
    sourceMode: "youtube" as const,
    url: "",
    urlTouched: false,
    urlValidation: { valid: false as const, reason: "empty" as const },
    isFetchingMetadata: false,
    metadata: null,
    metadataError: null,
    downloadingQuality: null,
    officialSavedPath: null,
    officialError: null,
    localVideo: null,
    localVideoPreviewSrc: null,
    isStagingLocalVideo: false,
    localVideoError: null,
    youtubeVideo: null,
    youtubeVideoPreviewSrc: null,
    isDownloadingYoutubePreview: false,
    youtubePreviewProgress: 0,
    youtubePreviewError: null,
    timelineTakes: [] as TimelineTake[],
    isCapturingTake: false,
    continueGateWarning: null,
    onSourceModeChange: vi.fn(),
    onUrlChange: vi.fn(),
    onUrlBlur: vi.fn(),
    onFetch: vi.fn(),
    onLocalVideoSelected: vi.fn(),
    onClearLocalVideo: vi.fn(),
    onCaptureTake: vi.fn(),
    onRemoveTake: vi.fn(),
    onContinue: vi.fn(),
    onDownloadOfficial: vi.fn(),
    ...overrides,
  };
}

describe("StepVideoEdit", () => {
  beforeEach(() => {
    void setLocale("en", { reload: false });
  });

  it("renders Video Edit tabs for YouTube URL and Local Video and switches source mode", async () => {
    const onSourceModeChange = vi.fn();
    render(StepVideoEdit, {
      props: baseProps({ onSourceModeChange }),
    });

    expect(screen.getByText(m.tools_thumbnail_video_edit_title())).toBeInTheDocument();
    const localTab = screen.getByTestId("video-source-tab-local");
    await fireEvent.click(localTab);
    expect(onSourceModeChange).toHaveBeenCalledWith("local");
  });

  it("shows Local Video drag-and-drop zone, tour banner, and Continue gate warning when prerequisites are missing", async () => {
    window.localStorage.removeItem("mig_thumbnail_video_edit_tour_dismissed");
    const onContinue = vi.fn();
    render(StepVideoEdit, {
      props: baseProps({
        sourceMode: "local",
        localVideoError: m.tools_thumbnail_local_video_invalid_error(),
        continueGateWarning: m.tools_thumbnail_continue_gate_local_video(),
        onContinue,
      }),
    });

    expect(screen.getByTestId("video-edit-tour")).toBeInTheDocument();
    expect(screen.getByTestId("local-video-dropzone")).toBeInTheDocument();
    expect(screen.getByTestId("local-video-error")).toHaveTextContent(
      m.tools_thumbnail_local_video_invalid_error(),
    );
    expect(screen.getByTestId("video-edit-continue")).toHaveAttribute(
      "aria-disabled",
      "true",
    );
    expect(screen.getByTestId("video-edit-continue-warning")).toHaveTextContent(
      m.tools_thumbnail_continue_gate_local_video(),
    );

    await fireEvent.click(screen.getByTestId("video-edit-continue"));
    expect(onContinue).toHaveBeenCalledTimes(1);

    await fireEvent.click(screen.getByTestId("video-edit-tour-dismiss"));
    expect(screen.queryByTestId("video-edit-tour")).not.toBeInTheDocument();
    expect(
      window.localStorage.getItem("mig_thumbnail_video_edit_tour_dismissed"),
    ).toBe("1");
  });

  it("renders YouTube preview download progress with cancel, then mounts <video> player and supports double-click take & untake without bubbling", async () => {
    const onCancelYoutubePreview = vi.fn();
    const onCaptureTake = vi.fn();
    const onRemoveTake = vi.fn();

    const { rerender } = render(StepVideoEdit, {
      props: baseProps({
        sourceMode: "youtube",
        isDownloadingYoutubePreview: true,
        youtubePreviewProgress: 0.42,
        onCancelYoutubePreview,
        onCaptureTake,
        onRemoveTake,
      }),
    });

    expect(screen.getByTestId("youtube-preview-downloading")).toHaveTextContent(
      "42%",
    );
    await fireEvent.click(screen.getByTestId("youtube-preview-cancel"));
    expect(onCancelYoutubePreview).toHaveBeenCalledTimes(1);

    // Once YouTube preview finishes downloading, the exact same <video> player mounts in Timeline Takes.
    await rerender(
      baseProps({
        sourceMode: "youtube",
        youtubeVideo: {
          ...sampleLocalVideo,
          session_id: "sess-yt-1",
          file_name: "Museum Guide",
        },
        youtubeVideoPreviewSrc: "http://asset.localhost/yt_video.mp4",
        timelineTakes: makeTakes(1),
        onCaptureTake,
        onRemoveTake,
      }),
    );

    expect(screen.getByTestId("video-edit-player")).toHaveAttribute(
      "src",
      "http://asset.localhost/yt_video.mp4",
    );

    // Double-click on timeline track captures a take without pressing Take Frame button.
    const scrubber = screen.getByTestId("timeline-scrubber");
    await fireEvent.dblClick(scrubber);
    expect(onCaptureTake).toHaveBeenCalledTimes(1);

    // Double-click directly on a take marker removes that take and does NOT bubble to track dblclick.
    onCaptureTake.mockClear();
    const marker = screen.getByTestId("timeline-take-marker");
    await fireEvent.dblClick(marker);
    expect(onRemoveTake).toHaveBeenCalledTimes(1);
    expect(onRemoveTake).toHaveBeenCalledWith("take-1");
    expect(onCaptureTake).not.toHaveBeenCalled();
  });

  it("renders interactive timeline scrubber, keyboard shortcuts (ArrowRight + T), markers, and max-6 cap", async () => {
    const onCaptureTake = vi.fn();
    const onRemoveTake = vi.fn();

    const { rerender } = render(StepVideoEdit, {
      props: baseProps({
        sourceMode: "local",
        localVideo: sampleLocalVideo,
        localVideoPreviewSrc: "http://asset.localhost/local_source.mp4",
        timelineTakes: makeTakes(2),
        onCaptureTake,
        onRemoveTake,
      }),
    });

    const scrubber = screen.getByTestId("timeline-scrubber");
    expect(scrubber).toHaveAttribute("role", "slider");
    expect(scrubber).toHaveAttribute("aria-valuemax", "120");
    expect(screen.getAllByTestId("timeline-take-marker")).toHaveLength(2);
    expect(screen.getAllByTestId("timeline-take-card")).toHaveLength(2);

    // Scrub right by 5s (Shift+ArrowRight), then press 'T' to capture a take.
    await fireEvent.keyDown(scrubber, { key: "ArrowRight", shiftKey: true });
    expect(scrubber).toHaveAttribute("aria-valuenow", "5");

    await fireEvent.keyDown(scrubber, { key: "t" });
    expect(onCaptureTake).toHaveBeenCalledWith(5);

    // Remove button invokes onRemoveTake with take_id.
    const removeButtons = screen.getAllByTestId("timeline-take-remove");
    await fireEvent.click(removeButtons[0]);
    expect(onRemoveTake).toHaveBeenCalledWith("take-1");

    // At 6/6 takes, Take Frame button is disabled and limit hint is shown.
    await rerender(
      baseProps({
        sourceMode: "local",
        localVideo: sampleLocalVideo,
        localVideoPreviewSrc: "http://asset.localhost/local_source.mp4",
        timelineTakes: makeTakes(6),
        onCaptureTake,
        onRemoveTake,
      }),
    );

    expect(screen.getByTestId("timeline-take-button")).toBeDisabled();
    expect(screen.getByTestId("timeline-take-limit-hint")).toHaveTextContent(
      m.tools_thumbnail_timeline_take_limit_hint(),
    );
    expect(screen.getByTestId("video-edit-continue")).toHaveAttribute(
      "aria-disabled",
      "false",
    );
  });
});
