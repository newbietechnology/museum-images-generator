import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import RemoveObjectPage from "../../routes/remove-object/+page.svelte";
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

function makeEraseModel(overrides: Partial<ModelInfo> = {}): ModelInfo {
  return {
    id: "migan",
    name: "MI-GAN",
    version: "1.0.0",
    feature: "erase_object",
    format: "onnx",
    license: "MIT",
    size_bytes: 30_000_000,
    sha256: "abc123",
    url: "https://example.com/migan.onnx",
    default: true,
    is_active_default: true,
    min_ram_mb: 2048,
    status: "installed",
    installed_path: "C:\\models\\migan.onnx",
    bytes_on_disk: 30_000_000,
    ...overrides,
  };
}

function mockBackend(width = 1200, height = 800) {
  return (cmd: string, args?: unknown) => {
    if (cmd === "get_image_info") {
      const path = (args as { path: string }).path;
      return Promise.resolve({
        width,
        height,
        format: "png",
        size_bytes: 240_000,
        has_alpha: false,
        preview_path: path,
      });
    }
    if (cmd === "enqueue_job") {
      return Promise.resolve({ job_id: "erase-job-1" });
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

describe("/remove-object route", () => {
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
    vi.restoreAllMocks();
  });

  it("gates processing with ModelRequiredBanner when no erase_object model is installed", () => {
    modelsStore.setModels([
      makeEraseModel({ status: "not_installed", installed_path: null }),
    ]);
    mockInvoke.mockImplementation(mockBackend());

    render(RemoveObjectPage);

    expect(screen.getByTestId("model-required-banner")).toBeInTheDocument();
  });

  it("loads single image with empty-mask guard, runs inpaint, supports Apply & Continue multi-pass + unsaved confirmation + Save", async () => {
    modelsStore.setModels([
      makeEraseModel(),
      makeEraseModel({
        id: "lama",
        name: "LaMa",
        default: false,
        is_active_default: false,
      }),
    ]);
    mockInvoke.mockImplementation(mockBackend(1200, 800));
    mockOpenDialog.mockResolvedValue([
      "C:\\photos\\vase.png",
      "C:\\photos\\extra.png",
    ]);
    mockSaveDialog.mockResolvedValue("C:\\exports\\vase-erased.png");

    // Mock 2D canvas context so offscreen mask export returns non-empty binary mask
    const mockCtx = {
      clearRect: vi.fn(),
      beginPath: vi.fn(),
      moveTo: vi.fn(),
      lineTo: vi.fn(),
      arc: vi.fn(),
      fill: vi.fn(),
      stroke: vi.fn(),
      lineCap: "round",
      lineJoin: "round",
      lineWidth: 1,
      strokeStyle: "#ffffff",
      fillStyle: "#ffffff",
      globalCompositeOperation: "source-over",
      getImageData: vi.fn(() => {
        const data = new Uint8ClampedArray(1200 * 800 * 4);
        data[3] = 255;
        return { data, width: 1200, height: 800 } as unknown as ImageData;
      }),
    };
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(
      mockCtx as unknown as CanvasRenderingContext2D,
    );
    vi.spyOn(HTMLCanvasElement.prototype, "toDataURL").mockReturnValue(
      "data:image/png;base64,MOCKMASK",
    );

    render(RemoveObjectPage);

    // Upload via Dropzone button
    const browseBtn = screen.getByRole("button", { name: "Pick Files" });
    await fireEvent.click(browseBtn);

    await waitFor(() => {
      expect(screen.getByTestId("mask-editor-stage")).toBeInTheDocument();
    });
    expect(
      screen.getByTestId("erase-single-image-notice"),
    ).toBeInTheDocument();

    // Empty mask keeps Erase Object button disabled with hint
    const eraseBtn = screen.getByRole("button", { name: /^erase object$/i });
    expect(eraseBtn).toBeDisabled();
    expect(screen.getByTestId("erase-empty-mask-hint")).toBeInTheDocument();

    // Paint a stroke on the MaskEditor stage
    const stageEl = screen.getByTestId("mask-editor-stage");
    await fireEvent.pointerDown(stageEl, { button: 0, clientX: 50, clientY: 50 });
    await fireEvent.pointerMove(stageEl, { clientX: 80, clientY: 80 });
    await fireEvent.pointerUp(stageEl, { button: 0, clientX: 80, clientY: 80 });

    await waitFor(() => {
      expect(eraseBtn).toBeEnabled();
    });

    await fireEvent.click(eraseBtn);

    await waitFor(() => {
      const enqueueCall = mockInvoke.mock.calls.find(
        ([cmd]) => cmd === "enqueue_job",
      );
      expect(enqueueCall).toBeDefined();
      const args = enqueueCall?.[1] as {
        kind: string;
        payload: { inputs: string[]; options: Record<string, unknown> };
      };
      expect(args.kind).toBe("inpaint");
      expect(args.payload.inputs).toEqual(["C:\\photos\\vase.png"]);
      expect(args.payload.options.model_id).toBe("migan");
      expect(args.payload.options.output_format).toBe("png");
      expect(args.payload.options.mask_png_base64).toBe(
        "data:image/png;base64,MOCKMASK",
      );
    });

    // Emit completed inpaint job event
    const completedEvent: JobProgressEvent = {
      job_id: "erase-job-1",
      kind: "inpaint",
      status: "completed",
      progress: 1,
      message_key: "common_status_completed",
      item_index: 1,
      item_total: 1,
      result: {
        input_path: "C:\\photos\\vase.png",
        output_path: "C:\\cache\\vase_pass1.png",
        model_id: "migan",
        model_profile: "mi_gan",
        active_provider: "direct_ml",
        fallback_to_cpu: false,
        source_format: "png",
        output_format: "png",
        width: 1200,
        height: 800,
        has_alpha: false,
        mask_coverage: 0.08,
        crop_rect: { x: 0, y: 0, width: 512, height: 512 },
        original_size_bytes: 240_000,
        output_size_bytes: 235_000,
        skipped: false,
        warnings: [],
      },
    };
    emitMockTauriEvent(JOB_PROGRESS_EVENT, completedEvent);

    await waitFor(() => {
      expect(screen.getByTestId("erase-result-content")).toBeInTheDocument();
    });

    // Save Image works from Result step
    await fireEvent.click(screen.getByRole("button", { name: /save image/i }));
    await waitFor(() => {
      expect(screen.getByTestId("erase-save-feedback")).toHaveTextContent(
        "C:\\exports\\vase-erased.png",
      );
    });

    // Click Apply & Continue to enter Pass 1 on MaskEditor
    await fireEvent.click(
      screen.getByRole("button", { name: /apply & continue/i }),
    );
    await waitFor(() => {
      expect(screen.getByTestId("erase-pass-badge")).toHaveTextContent("Pass 1");
    });

    // Ctrl+Z reverts from Pass 1 back to Pass 0 (Original)
    await fireEvent.keyDown(window, { key: "z", ctrlKey: true });
    await waitFor(() => {
      expect(screen.getByTestId("erase-pass-badge")).toHaveTextContent(
        "Original",
      );
    });

    // Clicking Change Image with active history prompts confirmation dialog
    await fireEvent.click(
      screen.getByRole("button", { name: /change image/i }),
    );
    await waitFor(() => {
      expect(screen.getByText(/discard edit history/i)).toBeInTheDocument();
    });
  });

  it("disables Run when Eraser clears painted coverage and supports offline Ctrl+Z/Ctrl+Y undo/redo", async () => {
    modelsStore.setModels([makeEraseModel()]);
    // EXIF-normalized portrait dimensions (480x640)
    mockInvoke.mockImplementation(mockBackend(480, 640));
    mockOpenDialog.mockResolvedValue(["C:\\photos\\portrait_exif.jpg"]);

    let hasPaintedPixels = false;
    const mockCtx = {
      save: vi.fn(),
      restore: vi.fn(),
      scale: vi.fn(),
      translate: vi.fn(),
      transform: vi.fn(),
      setTransform: vi.fn(),
      resetTransform: vi.fn(),
      clip: vi.fn(),
      rect: vi.fn(),
      closePath: vi.fn(),
      fillRect: vi.fn(),
      strokeRect: vi.fn(),
      drawImage: vi.fn(),
      setLineDash: vi.fn(),
      clearRect: vi.fn(() => {
        hasPaintedPixels = false;
      }),
      beginPath: vi.fn(),
      moveTo: vi.fn(),
      lineTo: vi.fn(),
      arc: vi.fn(),
      fill: vi.fn(function (this: { globalCompositeOperation: string }) {
        hasPaintedPixels = this.globalCompositeOperation !== "destination-out";
      }),
      stroke: vi.fn(function (this: { globalCompositeOperation: string }) {
        hasPaintedPixels = this.globalCompositeOperation !== "destination-out";
      }),
      lineCap: "round",
      lineJoin: "round",
      lineWidth: 1,
      strokeStyle: "#ffffff",
      fillStyle: "#ffffff",
      globalAlpha: 1,
      globalCompositeOperation: "source-over",
      getImageData: vi.fn(() => {
        const data = new Uint8ClampedArray(480 * 640 * 4);
        if (hasPaintedPixels) {
          data[3] = 255;
        }
        return { data, width: 480, height: 640 } as unknown as ImageData;
      }),
      putImageData: vi.fn(),
    };
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(
      mockCtx as unknown as CanvasRenderingContext2D,
    );
    vi.spyOn(HTMLCanvasElement.prototype, "toDataURL").mockReturnValue(
      "data:image/png;base64,MOCKMASK",
    );

    render(RemoveObjectPage);

    await fireEvent.click(screen.getByRole("button", { name: "Pick Files" }));
    await waitFor(() => {
      expect(screen.getByTestId("mask-editor-stage")).toBeInTheDocument();
    });

    // Mask visibility eye toggle must stay removed
    expect(
      screen.queryByRole("button", { name: /mask visibility|hide mask|show mask/i }),
    ).not.toBeInTheDocument();

    const eraseBtn = screen.getByRole("button", { name: /^erase object$/i });
    const stageEl = screen.getByTestId("mask-editor-stage");
    expect(eraseBtn).toBeDisabled();

    // 1. Paint brush stroke -> measured mask coverage > 0 enables Run
    await fireEvent.pointerDown(stageEl, { button: 0, clientX: 60, clientY: 60 });
    await fireEvent.pointerMove(stageEl, { clientX: 100, clientY: 100 });
    await fireEvent.pointerUp(stageEl, { button: 0, clientX: 100, clientY: 100 });
    await waitFor(() => {
      expect(eraseBtn).toBeEnabled();
    });

    // 2. Switch to Eraser (E) and erase all painted pixels -> measured coverage = 0 disables Run
    await fireEvent.keyDown(window, { key: "e" });
    await fireEvent.pointerDown(stageEl, { button: 0, clientX: 60, clientY: 60 });
    await fireEvent.pointerMove(stageEl, { clientX: 100, clientY: 100 });
    await fireEvent.pointerUp(stageEl, { button: 0, clientX: 100, clientY: 100 });
    await waitFor(() => {
      expect(eraseBtn).toBeDisabled();
    });

    // 3. Ctrl+Z undoes the eraser stroke -> Run re-enables; Ctrl+Y redoes -> Run disables again
    await fireEvent.keyDown(window, { key: "z", ctrlKey: true });
    await waitFor(() => {
      expect(eraseBtn).toBeEnabled();
    });

    await fireEvent.keyDown(window, { key: "y", ctrlKey: true });
    await waitFor(() => {
      expect(eraseBtn).toBeDisabled();
    });
  });
});
