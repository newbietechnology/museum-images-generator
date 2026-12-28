import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import EnhancePage from "../../routes/enhance/+page.svelte";
import { setLocale } from "$lib/paraglide/runtime";
import { jobsStore } from "$lib/stores/jobs.svelte";
import { modelsStore } from "$lib/stores/models.svelte";
import { settingsStore } from "$lib/stores/settings.svelte";
import {
  JOB_PROGRESS_EVENT,
  type JobProgressEvent,
  type ModelInfo,
} from "$lib/types/ipc";
import {
  emitMockTauriEvent,
  mockInvoke,
  mockIsTauri,
  mockOpenDialog,
  mockSaveDialog,
  resetTauriMocks,
} from "../tauri-mocks";

function makeUpscaleModel(overrides: Partial<ModelInfo> = {}): ModelInfo {
  return {
    id: "realesr-general-x4v3",
    name: "Real-ESRGAN General x4v3",
    version: "1.0.0",
    feature: "upscale",
    format: "onnx",
    license: "BSD-3-Clause",
    size_bytes: 4_866_417,
    sha256: "abc123",
    url: "https://example.com/realesr-general-x4v3.onnx",
    default: true,
    is_active_default: true,
    min_ram_mb: 2048,
    status: "installed",
    installed_path: "C:\\models\\realesr-general-x4v3.onnx",
    bytes_on_disk: 4_866_417,
    ...overrides,
  };
}

function mockImageInfo(width: number, height: number, hasAlpha = false) {
  return (cmd: string, args?: unknown) => {
    if (cmd === "get_image_info") {
      const path = (args as { path: string }).path;
      return Promise.resolve({
        width,
        height,
        format: "png",
        size_bytes: 320_000,
        has_alpha: hasAlpha,
        preview_path: path,
      });
    }
    if (cmd === "enqueue_job") {
      return Promise.resolve({ job_id: "upscale-job-1" });
    }
    if (cmd === "cancel_job") {
      return Promise.resolve(true);
    }
    if (cmd === "save_images") {
      const req = args as { target: { destination_path: string } };
      return Promise.resolve({
        saved_count: 1,
        destination: req.target.destination_path,
        saved_paths: [req.target.destination_path],
        failures: [],
      });
    }
    return Promise.resolve(null);
  };
}

describe("/enhance route", () => {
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

  it("gates processing with ModelRequiredBanner when no upscale model is installed", async () => {
    modelsStore.setModels([
      makeUpscaleModel({
        status: "not_installed",
        installed_path: null,
        bytes_on_disk: 0,
      }),
    ]);
    mockOpenDialog.mockResolvedValue(["C:\\images\\artifact.png"]);
    mockInvoke.mockImplementation(mockImageInfo(1024, 768));

    render(EnhancePage);

    expect(screen.getByTestId("model-required-banner")).toBeInTheDocument();

    await fireEvent.click(screen.getByRole("button", { name: "Pick Files" }));

    await waitFor(() => {
      expect(
        screen.getByTestId("enhance-source-resolution-badge"),
      ).toHaveTextContent("1024 × 768 px");
    });

    expect(
      screen.getByRole("button", { name: "Upscale Image" }),
    ).toBeDisabled();
  });

  it("shows single-image notice when multiple files are dropped, runs upscale with Tile X/Y progress, and displays zoomed Before/After + Save", async () => {
    modelsStore.setModels([makeUpscaleModel()]);
    mockOpenDialog.mockResolvedValue([
      "C:\\images\\first.png",
      "C:\\images\\second.png",
    ]);
    mockSaveDialog.mockResolvedValue("C:\\exports\\first_4x.png");
    mockInvoke.mockImplementation(mockImageInfo(512, 512, true));

    render(EnhancePage);

    await fireEvent.click(screen.getByRole("button", { name: "Pick Files" }));

    await waitFor(() => {
      expect(
        screen.getByTestId("enhance-single-image-notice"),
      ).toBeInTheDocument();
      expect(screen.getByTestId("enhance-resolution-card")).toHaveTextContent(
        "512 × 512 → 2048 × 2048 px",
      );
    });

    await fireEvent.click(screen.getByRole("button", { name: "Upscale Image" }));

    await waitFor(() => {
      const enqueueCall = mockInvoke.mock.calls.find(
        (call) => call[0] === "enqueue_job",
      );
      expect(enqueueCall).toBeDefined();
      const args = enqueueCall?.[1] as {
        kind: string;
        payload: { inputs: string[]; options: Record<string, unknown> };
      };
      expect(args.kind).toBe("upscale");
      expect(args.payload.inputs).toEqual(["C:\\images\\first.png"]);
      expect(args.payload.options).toMatchObject({
        scale: "4x",
        model_id: "realesr-general-x4v3",
        output_format: "png",
      });
    });

    const runningEvent: JobProgressEvent = {
      job_id: "upscale-job-1",
      kind: "upscale",
      status: "running",
      progress: 0.5,
      message_key: "job_upscale_tile",
      message_params: { tile: 2, total: 4, label: "Tile 2/4" },
      item_index: 2,
      item_total: 4,
    };
    emitMockTauriEvent(JOB_PROGRESS_EVENT, runningEvent);

    await waitFor(() => {
      expect(screen.getByText("Tile 2 / 4")).toBeInTheDocument();
      expect(screen.queryByText(/Item 2 \/ 4/)).not.toBeInTheDocument();
    });

    const completedEvent: JobProgressEvent = {
      job_id: "upscale-job-1",
      kind: "upscale",
      status: "completed",
      progress: 1,
      message_key: "job_completed",
      item_index: 1,
      item_total: 1,
      result: {
        input_path: "C:\\images\\first.png",
        output_path: "C:\\cache\\first_4x.png",
        scale: "4x",
        has_alpha: true,
        model_id: "realesr-general-x4v3",
        model_profile: "general_x4v3",
        active_provider: "cpu",
        fallback_to_cpu: true,
        source_format: "png",
        output_format: "png",
        source_width: 512,
        source_height: 512,
        output_width: 2048,
        output_height: 2048,
        tile_count: 4,
        tile_size_used: 256,
        tile_pad_used: 24,
        original_size_bytes: 320_000,
        output_size_bytes: 1_240_000,
        skipped: false,
        warnings: ["direct_ml_fallback_to_cpu", "tile_size_halved_on_vram_oom"],
      },
    };
    emitMockTauriEvent(JOB_PROGRESS_EVENT, completedEvent);

    await waitFor(() => {
      expect(screen.getByTestId("enhance-result-content")).toBeInTheDocument();
      expect(
        screen.getByText(/Upscaled 4x \(2048×2048 px, PNG\)/),
      ).toBeInTheDocument();
      expect(
        screen.getByText(/GPU acceleration unavailable — completed on CPU\./),
      ).toBeInTheDocument();
      expect(
        screen.getByText(/GPU memory was low — tile size was automatically reduced/),
      ).toBeInTheDocument();
    });

    await fireEvent.click(screen.getByRole("button", { name: "Save Image" }));

    await waitFor(() => {
      expect(screen.getByTestId("enhance-save-feedback")).toHaveTextContent(
        "Saved upscaled image to C:\\exports\\first_4x.png",
      );
    });
  });

  it("requires UpscaleSizeGuardModal above 4096 px, supports Switch to 2x, and blocks outputs above 16,383 px for WebP", async () => {
    modelsStore.setModels([makeUpscaleModel()]);
    mockOpenDialog.mockResolvedValue(["C:\\images\\huge.png"]);
    mockInvoke.mockImplementation(mockImageInfo(4096, 2000));

    render(EnhancePage);

    await fireEvent.click(screen.getByRole("button", { name: "Pick Files" }));

    await waitFor(() => {
      expect(screen.getByTestId("enhance-size-guard-banner")).toBeInTheDocument();
      expect(screen.getByTestId("enhance-resolution-card")).toHaveTextContent(
        "4096 × 2000 → 16384 × 8000 px",
      );
    });

    // At 4096x2000 @ 4x = 16384px -> PNG is allowed, WebP (max 16383px) must be blocked!
    const runButton = screen.getByRole("button", { name: "Upscale Image" });
    expect(runButton).toBeEnabled();

    await fireEvent.click(screen.getByRole("radio", { name: "WebP" }));
    await waitFor(() => {
      expect(screen.getByTestId("enhance-output-cap-alert")).toBeInTheDocument();
      expect(runButton).toBeDisabled();
    });

    // Switch back to PNG and test > 4096 px confirmation modal with Switch to 2x
    await fireEvent.click(screen.getByRole("radio", { name: "PNG" }));
    mockOpenDialog.mockResolvedValue(["C:\\images\\scan5000.png"]);
    mockInvoke.mockImplementation(mockImageInfo(5000, 3000));
    await fireEvent.click(screen.getByRole("button", { name: "Change Image" }));

    await waitFor(() => {
      expect(
        screen.getByTestId("enhance-source-resolution-badge"),
      ).toHaveTextContent("5000 × 3000 px");
    });

    // At 5000px @ 4x = 20000px > 16384px -> blocked until switched to 2x (10000px)
    expect(screen.getByRole("button", { name: "Upscale Image" })).toBeDisabled();

    await fireEvent.click(screen.getByRole("button", { name: "2x" }));
    await waitFor(() => {
      expect(screen.getByRole("button", { name: "Upscale Image" })).toBeEnabled();
    });

    // 5000 > 4096 -> clicking Upscale opens UpscaleSizeGuardModal without enqueueing yet
    await fireEvent.click(screen.getByRole("button", { name: "Upscale Image" }));

    await waitFor(() => {
      expect(
        screen.getByText("High-Resolution Output Warning"),
      ).toBeInTheDocument();
    });
    expect(mockInvoke).not.toHaveBeenCalledWith("enqueue_job", expect.anything());

    await fireEvent.click(
      screen.getByRole("button", { name: "Continue Anyway" }),
    );

    await waitFor(() => {
      const enqueueCall = mockInvoke.mock.calls.find(
        (call) => call[0] === "enqueue_job",
      );
      expect(enqueueCall).toBeDefined();
      const args = enqueueCall?.[1] as {
        kind: string;
        payload: { inputs: string[]; options: Record<string, unknown> };
      };
      expect(args.kind).toBe("upscale");
      expect(args.payload.inputs).toEqual(["C:\\images\\scan5000.png"]);
      expect(args.payload.options).toMatchObject({ scale: "2x" });
    });
  });
});
