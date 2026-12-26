import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import RemoveBgPage from "../../routes/remove-bg/+page.svelte";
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

function makeModel(overrides: Partial<ModelInfo> = {}): ModelInfo {
  return {
    id: "birefnet-lite",
    name: "BiRefNet-lite",
    version: "1.0.0",
    feature: "remove_bg",
    format: "onnx",
    license: "MIT",
    size_bytes: 184_549_376,
    sha256: "abc123",
    url: "https://example.com/birefnet-lite.onnx",
    default: true,
    is_active_default: true,
    min_ram_mb: 2048,
    status: "installed",
    installed_path: "C:\\models\\birefnet-lite.onnx",
    bytes_on_disk: 184_549_376,
    ...overrides,
  };
}

describe("/remove-bg route", () => {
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

  it("gates processing with ModelRequiredBanner when no segmentation model is installed", async () => {
    modelsStore.setModels([
      makeModel({ status: "not_installed", installed_path: null, bytes_on_disk: 0 }),
    ]);
    mockOpenDialog.mockResolvedValue(["C:\\images\\portrait.png"]);
    mockInvoke.mockImplementation((cmd: string, args?: unknown) => {
      if (cmd === "get_image_info") {
        const path = (args as { path: string }).path;
        return Promise.resolve({
          width: 1024,
          height: 1024,
          format: "png",
          size_bytes: 320_000,
          has_alpha: false,
          preview_path: path,
        });
      }
      return Promise.resolve([]);
    });

    render(RemoveBgPage);

    expect(screen.getByTestId("model-required-banner")).toBeInTheDocument();
    await fireEvent.click(screen.getByRole("button", { name: /Pick Files/i }));

    await waitFor(() => {
      expect(
        screen.getByRole("button", { name: /^Remove Background$/i }),
      ).toBeDisabled();
    });
  });

  it("processes a single image with transparent checkerboard preview and saves cutout", async () => {
    modelsStore.setModels([makeModel()]);
    mockOpenDialog.mockResolvedValue(["C:\\images\\product.png"]);
    mockSaveDialog.mockResolvedValue("D:\\Saved\\product_nobg.png");

    mockInvoke.mockImplementation((cmd: string, args?: unknown) => {
      if (cmd === "get_image_info") {
        const path = (args as { path: string }).path;
        const previewPath = path.includes("product_nobg.png")
          ? "C:\\AppCache\\previews\\product_nobg_preview.png"
          : "C:\\AppCache\\previews\\product_preview.png";
        return Promise.resolve({
          width: 1024,
          height: 1024,
          format: "png",
          size_bytes: 512_000,
          has_alpha: path.includes("product_nobg.png"),
          preview_path: previewPath,
        });
      }
      if (cmd === "enqueue_job") {
        return Promise.resolve({ job_id: "job-rb-1" });
      }
      if (cmd === "save_images") {
        return Promise.resolve({
          saved_count: 1,
          destination: "D:\\Saved\\product_nobg.png",
          saved_paths: ["D:\\Saved\\product_nobg.png"],
          failures: [],
        });
      }
      return Promise.resolve([]);
    });

    render(RemoveBgPage);

    expect(screen.queryByTestId("model-required-banner")).not.toBeInTheDocument();
    await fireEvent.click(screen.getByRole("button", { name: /Pick Files/i }));

    const runButton = await screen.findByRole("button", {
      name: /^Remove Background$/i,
    });
    expect(runButton).toBeEnabled();

    await fireEvent.click(runButton);

    await waitFor(() => {
      const enqueueCall = mockInvoke.mock.calls.find(
        ([cmd]) => cmd === "enqueue_job",
      );
      expect(enqueueCall).toBeDefined();
      const args = enqueueCall?.[1] as {
        kind: string;
        payload: { inputs: string[]; options: Record<string, unknown> };
      };
      expect(args.kind).toBe("remove_bg");
      expect(args.payload.inputs).toEqual(["C:\\images\\product.png"]);
      expect(args.payload.options).toMatchObject({
        model_id: "birefnet-lite",
        background: { mode: "transparent" },
        output_format: "png",
      });
    });

    emitMockTauriEvent<JobProgressEvent>(JOB_PROGRESS_EVENT, {
      job_id: "job-rb-1",
      kind: "remove_bg",
      status: "completed",
      progress: 1,
      message_key: "common_status_completed",
      item_index: 1,
      item_total: 1,
      result: {
        processed_count: 1,
        skipped_count: 0,
        failed_count: 0,
        fallback_to_cpu: false,
        total_original_bytes: 512_000,
        total_output_bytes: 280_000,
        items: [
          {
            input_path: "C:\\images\\product.png",
            output_path: "C:\\temp\\product_nobg.png",
            model_id: "birefnet-lite",
            active_provider: "direct_ml",
            fallback_to_cpu: false,
            source_format: "png",
            output_format: "png",
            width: 1024,
            height: 1024,
            original_size_bytes: 512_000,
            output_size_bytes: 280_000,
            skipped: false,
            warnings: [],
          },
        ],
      },
    });

    await waitFor(() => {
      expect(screen.getByTestId("before-after-stage")).toBeInTheDocument();
    });
    expect(screen.getByTestId("before-after-stage")).toHaveClass(
      "bg-checkerboard",
    );
    expect(mockInvoke).toHaveBeenCalledWith("get_image_info", {
      path: "C:\\temp\\product_nobg.png",
    });
    const afterImg = screen.getByAltText("After");
    expect(afterImg.getAttribute("src")).toContain("product_nobg_preview.png");

    await fireEvent.click(screen.getByRole("button", { name: /Save Image/i }));
    await waitFor(() => {
      expect(screen.getByTestId("remove-bg-save-feedback")).toBeInTheDocument();
    });
  });

  it("supports solid color mode and batch queue with per-item failure isolation and CPU fallback notice", async () => {
    modelsStore.setModels([makeModel()]);
    mockOpenDialog.mockResolvedValue([
      "C:\\images\\ok.jpg",
      "C:\\images\\broken.jpg",
    ]);

    mockInvoke.mockImplementation((cmd: string, args?: unknown) => {
      if (cmd === "get_image_info") {
        const path = (args as { path: string }).path;
        return Promise.resolve({
          width: 800,
          height: 800,
          format: "jpeg",
          size_bytes: 200_000,
          has_alpha: false,
          preview_path: path,
        });
      }
      if (cmd === "enqueue_job") {
        return Promise.resolve({ job_id: "job-rb-batch" });
      }
      return Promise.resolve([]);
    });

    render(RemoveBgPage);
    await fireEvent.click(screen.getByRole("button", { name: /Pick Files/i }));

    await waitFor(() => {
      expect(screen.getAllByTestId("batch-queue-item")).toHaveLength(2);
    });

    await fireEvent.click(screen.getByRole("radio", { name: /Solid Color/i }));
    expect(
      screen.getByTestId("remove-bg-solid-color-controls"),
    ).toBeInTheDocument();

    await fireEvent.click(
      screen.getByRole("button", { name: /^Remove Backgrounds$/i }),
    );

    await waitFor(() => {
      const enqueueCall = mockInvoke.mock.calls.find(
        ([cmd]) => cmd === "enqueue_job",
      );
      expect(enqueueCall).toBeDefined();
      const args = enqueueCall?.[1] as {
        kind: string;
        payload: { options: Record<string, unknown> };
      };
      expect(args.kind).toBe("remove_bg");
      expect(args.payload.options).toMatchObject({
        background: {
          mode: "solid_color",
          color: { r: 255, g: 255, b: 255 },
        },
      });
    });

    emitMockTauriEvent<JobProgressEvent>(JOB_PROGRESS_EVENT, {
      job_id: "job-rb-batch",
      kind: "remove_bg",
      status: "completed",
      progress: 1,
      message_key: "common_status_completed",
      item_index: 2,
      item_total: 2,
      result: {
        processed_count: 1,
        skipped_count: 0,
        failed_count: 1,
        fallback_to_cpu: true,
        total_original_bytes: 200_000,
        total_output_bytes: 150_000,
        items: [
          {
            input_path: "C:\\images\\ok.jpg",
            output_path: "C:\\temp\\ok_nobg.png",
            model_id: "birefnet-lite",
            active_provider: "cpu",
            fallback_to_cpu: true,
            source_format: "jpeg",
            output_format: "png",
            width: 800,
            height: 800,
            original_size_bytes: 200_000,
            output_size_bytes: 150_000,
            skipped: false,
            warnings: ["direct_ml_fallback_to_cpu"],
          },
          {
            input_path: "C:\\images\\broken.jpg",
            model_id: "birefnet-lite",
            fallback_to_cpu: false,
            output_format: "png",
            width: 0,
            height: 0,
            original_size_bytes: 200_000,
            output_size_bytes: 0,
            skipped: false,
            error_code: "ErrDecodeFailed",
            error_message: "corrupt file",
          },
        ],
      },
    });

    await waitFor(() => {
      expect(screen.getByTestId("remove-bg-result-content")).toBeInTheDocument();
    });
    expect(screen.getAllByTestId("batch-queue-item")).toHaveLength(2);
    expect(screen.getByText(/1 completed, 1 failed/i)).toBeInTheDocument();
  });
});
