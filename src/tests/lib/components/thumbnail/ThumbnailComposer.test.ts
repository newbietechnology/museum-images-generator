import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import Konva from "konva";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import ThumbnailComposer from "$lib/components/thumbnail/ThumbnailComposer.svelte";
import { setLocale } from "$lib/paraglide/runtime";
import { jobsStore } from "$lib/stores/jobs.svelte";
import { modelsStore } from "$lib/stores/models.svelte";
import {
  JOB_PROGRESS_EVENT,
  type JobProgressEvent,
  type ModelInfo,
} from "$lib/types/ipc";
import type { ThumbnailResultItem } from "$lib/types/thumbnail";
import {
  emitMockTauriEvent,
  mockInvoke,
  mockIsTauri,
  mockSaveDialog,
  resetTauriMocks,
} from "../../../tauri-mocks";

const SAMPLE_ITEM: ThumbnailResultItem = {
  id: "thumb-1",
  index: 0,
  title: "SECRET MUSEUM VAULT",
  output_path: "C:\\cache\\variant_01.jpg",
  preview_src: "asset://localhost/C:/cache/variant_01.jpg",
  background_path: "C:\\cache\\variant_01_bg.jpg",
  background_preview_src: "asset://localhost/C:/cache/variant_01_bg.jpg",
  face_layer_path: "C:\\cache\\variant_01_face.png",
  face_layer_preview_src: "asset://localhost/C:/cache/variant_01_face.png",
  width: 1280,
  height: 720,
  size_bytes: 420_000,
  aspect_ratio: "16:9",
  template_id: "classic_hook",
  blueprint: {
    frame_index: 0,
    headline: "SECRET MUSEUM VAULT",
    template_id: "bold_left",
    face_placement: "right",
    color_grade: "vibrant",
    accent_hex: "#FACC15",
  },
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
    installed_path: "C:\\models\\model.onnx",
    bytes_on_disk: 180_000_000,
    ...overrides,
  };
}

describe("ThumbnailComposer", () => {
  let unsubscribeJobs: (() => void) | null = null;

  beforeEach(() => {
    resetTauriMocks();
    jobsStore.reset();
    modelsStore.reset();
    void setLocale("en", { reload: false });
    mockIsTauri.mockReturnValue(true);
    unsubscribeJobs = jobsStore.subscribe();
  });

  afterEach(() => {
    unsubscribeJobs?.();
    unsubscribeJobs = null;
    jobsStore.reset();
    modelsStore.reset();
    vi.restoreAllMocks();
  });

  it("switches 16:9 <-> 9:16 aspect ratios, edits headline, and guards Back with unsaved confirmation (Review Focus #5)", async () => {
    const onBack = vi.fn();
    render(ThumbnailComposer, {
      props: {
        item: SAMPLE_ITEM,
        sessionId: "sess-1",
        uploadedFace: null,
        onBack,
      },
    });

    expect(screen.getByTestId("thumbnail-composer-stage")).toHaveAttribute(
      "data-aspect-ratio",
      "16:9",
    );
    expect(screen.getByText("16:9 · 1280×720")).toBeInTheDocument();

    // Switch to 9:16 Shorts
    await fireEvent.click(screen.getByRole("button", { name: /9:16 Shorts/i }));
    expect(screen.getByTestId("thumbnail-composer-stage")).toHaveAttribute(
      "data-aspect-ratio",
      "9:16",
    );
    expect(screen.getByText("9:16 · 720×1280")).toBeInTheDocument();

    // Back with unsaved changes opens confirmation dialog instead of silently leaving
    await fireEvent.click(
      screen.getByRole("button", { name: "Back to Results" }),
    );
    expect(onBack).not.toHaveBeenCalled();
    expect(screen.getByText("Discard thumbnail edits?")).toBeInTheDocument();

    await fireEvent.click(
      screen.getByRole("button", { name: "Discard & Back" }),
    );
    expect(onBack).toHaveBeenCalledTimes(1);
  });

  it("disables Edit With AI, Delete Object, and Remove BG gracefully when models are missing (Review Focus #4)", () => {
    modelsStore.setModels([
      makeModel({
        id: "birefnet-lite",
        feature: "remove_bg",
        status: "not_installed",
        installed_path: null,
        bytes_on_disk: 0,
      }),
      makeModel({
        id: "migan",
        feature: "erase_object",
        status: "not_installed",
        installed_path: null,
        bytes_on_disk: 0,
      }),
      makeModel({
        id: "smolvlm-500m",
        feature: "yt_context_vlm",
        format: "gguf",
        status: "not_installed",
        installed_path: null,
        bytes_on_disk: 0,
      }),
    ]);

    render(ThumbnailComposer, {
      props: {
        item: SAMPLE_ITEM,
        sessionId: "sess-1",
        uploadedFace: null,
        onBack: vi.fn(),
      },
    });

    expect(
      screen.getByRole("button", { name: "Generate AI" }),
    ).toBeDisabled();
    expect(
      screen.getByRole("button", { name: "Delete Object" }),
    ).toBeDisabled();
    expect(screen.getByRole("button", { name: "Remove BG" })).toBeDisabled();
    expect(
      screen.getByRole("button", { name: "Save File" }),
    ).not.toBeDisabled();
    expect(
      screen.getAllByRole("button", { name: "Open Model Settings" }).length,
    ).toBeGreaterThanOrEqual(1);
  });

  it("dispatches Edit With AI (yt_analyze ai_edit), updates headline, and supports Undo/Redo", async () => {
    modelsStore.setModels([
      makeModel({
        id: "qwen3-vl-2b",
        feature: "yt_context_vlm",
        format: "gguf",
        status: "installed",
      }),
    ]);

    const capturedCalls: Array<Record<string, unknown>> = [];
    mockInvoke.mockImplementation((cmd: string, args?: unknown) => {
      if (cmd === "enqueue_job") {
        capturedCalls.push(args as Record<string, unknown>);
        return Promise.resolve({ job_id: "ai-edit-1" });
      }
      return Promise.resolve(null);
    });

    render(ThumbnailComposer, {
      props: {
        item: SAMPLE_ITEM,
        sessionId: "sess-77",
        uploadedFace: null,
        onBack: vi.fn(),
      },
    });

    const prompt = screen.getByLabelText("Edit With AI");
    await fireEvent.input(prompt, {
      target: { value: "Make headline bolder and warmer" },
    });
    await fireEvent.click(screen.getByRole("button", { name: "Generate AI" }));

    await waitFor(() => {
      expect(capturedCalls[0]?.kind).toBe("yt_analyze");
    });
    const payload = capturedCalls[0]?.payload as {
      options?: Record<string, unknown>;
    };
    expect(payload.options?.mode).toBe("ai_edit");
    expect(payload.options?.session_id).toBe("sess-77");

    emitMockTauriEvent(JOB_PROGRESS_EVENT, {
      job_id: "ai-edit-1",
      kind: "yt_analyze",
      status: "completed",
      progress: 1,
      message_key: "rendering_variants",
      item_index: 1,
      item_total: 1,
      result: {
        blueprint: {
          ...SAMPLE_ITEM.blueprint,
          headline: "HIDDEN TREASURE!",
          color_grade: "cinematic_warm",
        },
        output_path: "C:\\cache\\ai_edit_1.jpg",
        width: 1280,
        height: 720,
        size_bytes: 310_000,
        model_id: "qwen3-vl-2b",
        used_cpu_fallback: false,
      },
    } satisfies JobProgressEvent);

    await waitFor(() => {
      expect(screen.getByLabelText("Headline")).toHaveValue("HIDDEN TREASURE!");
    });

    // Undo restores previous headline; Redo reapplies AI edit
    await fireEvent.keyDown(window, { key: "z", ctrlKey: true });
    expect(screen.getByLabelText("Headline")).toHaveValue("SECRET MUSEUM VAULT");

    await fireEvent.keyDown(window, { key: "y", ctrlKey: true });
    expect(screen.getByLabelText("Headline")).toHaveValue("HIDDEN TREASURE!");
  });

  it("dispatches 1-click Remove BG (JobKind::RemoveBg) and enables Text Behind Subject", async () => {
    modelsStore.setModels([
      makeModel({
        id: "birefnet-lite",
        feature: "remove_bg",
        status: "installed",
      }),
    ]);

    let capturedKind: string | null = null;
    mockInvoke.mockImplementation((cmd: string, args?: unknown) => {
      if (cmd === "enqueue_job") {
        capturedKind = (args as { kind: string }).kind;
        return Promise.resolve({ job_id: "rmbg-1" });
      }
      return Promise.resolve(null);
    });

    render(ThumbnailComposer, {
      props: {
        item: SAMPLE_ITEM,
        sessionId: "sess-1",
        uploadedFace: null,
        onBack: vi.fn(),
      },
    });

    await fireEvent.click(screen.getByRole("button", { name: "Remove BG" }));
    await waitFor(() => {
      expect(capturedKind).toBe("remove_bg");
    });

    emitMockTauriEvent(JOB_PROGRESS_EVENT, {
      job_id: "rmbg-1",
      kind: "remove_bg",
      status: "completed",
      progress: 1,
      message_key: "common_job_completed",
      item_index: 1,
      item_total: 1,
      result: {
        processed_count: 1,
        skipped_count: 0,
        failed_count: 0,
        fallback_to_cpu: false,
        total_original_bytes: 400_000,
        total_output_bytes: 280_000,
        items: [
          {
            input_path: SAMPLE_ITEM.background_path,
            output_path: "C:\\cache\\subject_cutout.png",
            model_id: "birefnet-lite",
            output_format: "png",
            width: 1280,
            height: 720,
            has_alpha: true,
            original_size_bytes: 400_000,
            output_size_bytes: 280_000,
            fallback_to_cpu: false,
            skipped: false,
            warnings: [],
          },
        ],
      },
    } satisfies JobProgressEvent);

    await waitFor(() => {
      expect(
        screen.getByLabelText("Place text behind subject"),
      ).toBeInTheDocument();
    });
  });

  it("opens Generate Video Title dialog, fetches suggestions, and applies one to Headline", async () => {
    mockInvoke.mockImplementation((cmd: string) => {
      if (cmd === "yt_generate_video_titles") {
        return Promise.resolve([
          "Inside the Secret Museum Vault!",
          "How Conservators Restore Priceless Art",
          "You Won't Believe What We Found",
        ]);
      }
      return Promise.resolve(null);
    });

    render(ThumbnailComposer, {
      props: {
        item: SAMPLE_ITEM,
        sessionId: "sess-titles",
        uploadedFace: null,
        onBack: vi.fn(),
      },
    });

    await fireEvent.click(
      screen.getByRole("button", { name: "Generate Video Title" }),
    );

    await waitFor(() => {
      expect(screen.getByTestId("thumbnail-titles-list")).toBeInTheDocument();
    });
    expect(
      screen.getByText("Inside the Secret Museum Vault!"),
    ).toBeInTheDocument();

    const applyButtons = screen.getAllByRole("button", {
      name: "Use as Headline",
    });
    await fireEvent.click(applyButtons[0]);

    await waitFor(() => {
      expect(screen.getByLabelText("Headline")).toHaveValue(
        "Inside the Secret Museum Vault!",
      );
    });
  });

  it("persists single Konva Stage across ResizeObserver and exports normalized 1280x720 via atomic save_images (Review Focus #2 & #3)", async () => {
    const originalDpr = window.devicePixelRatio;
    Object.defineProperty(window, "devicePixelRatio", {
      value: 1.5,
      configurable: true,
    });

    const mockCtx = {
      scale: vi.fn(),
      save: vi.fn(),
      restore: vi.fn(),
      clearRect: vi.fn(),
      fillRect: vi.fn(),
      beginPath: vi.fn(),
      arc: vi.fn(),
      fill: vi.fn(),
      moveTo: vi.fn(),
      lineTo: vi.fn(),
      stroke: vi.fn(),
      measureText: vi.fn(() => ({ width: 100 })),
      getImageData: vi.fn(() => ({ data: new Uint8ClampedArray(16) })),
    };
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockImplementation(
      (() => mockCtx) as unknown as typeof HTMLCanvasElement.prototype.getContext,
    );

    const createdStages: Array<{ size: ReturnType<typeof vi.fn>; destroy: ReturnType<typeof vi.fn> }> = [];
    const fakePngBase64 = "data:image/jpeg;base64,SGVsbG8=";
    const toDataUrlSpy = vi.fn(
      (opts?: { width?: number; pixelRatio?: number }) => {
        void opts;
        return fakePngBase64;
      },
    );
    const stageSpy = vi.spyOn(Konva, "Stage").mockImplementation(function (this: unknown) {
      const instance = {
        add: vi.fn(),
        size: vi.fn(),
        batchDraw: vi.fn(),
        destroy: vi.fn(),
        toDataURL: toDataUrlSpy,
      };
      createdStages.push(instance);
      return instance as unknown as Konva.Stage;
    });
    vi.spyOn(Konva, "Layer").mockImplementation(function (this: unknown) {
      return {
        add: vi.fn(),
        destroyChildren: vi.fn(),
        batchDraw: vi.fn(),
        position: vi.fn(),
        scale: vi.fn(),
        clip: vi.fn(),
        opacity: vi.fn(),
        visible: vi.fn(() => true),
        zIndex: vi.fn(),
        getNativeCanvasElement: () => ({ style: { opacity: "" } }),
      } as unknown as Konva.Layer;
    });

    const observerCallbacks: ResizeObserverCallback[] = [];
    const originalRO = globalThis.ResizeObserver;
    const originalRaf = globalThis.requestAnimationFrame;
    globalThis.requestAnimationFrame = (cb: FrameRequestCallback) => {
      cb(0);
      return 1;
    };
    globalThis.ResizeObserver = class {
      constructor(cb: ResizeObserverCallback) {
        observerCallbacks.push(cb);
      }
      observe() {}
      unobserve() {}
      disconnect() {}
    };

    mockSaveDialog.mockResolvedValue("C:\\exports\\edited-thumb.jpg");
    const savedTargets: Array<Record<string, unknown>> = [];
    mockInvoke.mockImplementation((cmd: string, args?: unknown) => {
      if (cmd === "save_images") {
        savedTargets.push((args as { target: Record<string, unknown> }).target);
        return Promise.resolve({
          saved_count: 1,
          saved_paths: ["C:\\exports\\edited-thumb.jpg"],
          destination: "C:\\exports\\edited-thumb.jpg",
          failures: [],
        });
      }
      return Promise.resolve(null);
    });

    try {
      render(ThumbnailComposer, {
        props: {
          item: SAMPLE_ITEM,
          sessionId: "sess-1",
          uploadedFace: null,
          onBack: vi.fn(),
        },
      });

      expect(stageSpy).toHaveBeenCalledTimes(1);

      // Simulate viewport resize — Stage must resize in place, never tear down
      const host = screen.getByTestId("thumbnail-composer-stage");
      vi.spyOn(host, "getBoundingClientRect").mockReturnValue({
        width: 1120,
        height: 680,
        top: 0,
        left: 0,
        right: 1120,
        bottom: 680,
        x: 0,
        y: 0,
        toJSON: () => ({}),
      });
      observerCallbacks[0]?.([], {} as ResizeObserver);
      expect(stageSpy).toHaveBeenCalledTimes(1);
      expect(createdStages[0].size).toHaveBeenCalledWith({
        width: 1120,
        height: 680,
      });

      // Click Save File -> exports at exact 1280px logical width regardless of 1.5x DPR
      await fireEvent.click(screen.getByRole("button", { name: "Save File" }));

      await waitFor(() => {
        expect(savedTargets[0]?.mode).toBe("base64_file");
      });
      expect(savedTargets[0]?.auto_optimize_jpeg).toBe(true);
      expect(savedTargets[0]?.max_bytes).toBe(2 * 1024 * 1024);

      const exportOpts = toDataUrlSpy.mock.calls[0]?.[0];
      expect(
        Math.round((exportOpts?.width ?? 0) * (exportOpts?.pixelRatio ?? 0)),
      ).toBe(1280);

      // After a successful save, Back to Results should not prompt to discard saved work
      await fireEvent.click(
        screen.getByRole("button", { name: "Back to Results" }),
      );
      expect(
        screen.queryByText("Discard thumbnail edits?"),
      ).not.toBeInTheDocument();
    } finally {
      Object.defineProperty(window, "devicePixelRatio", {
        value: originalDpr,
        configurable: true,
      });
      globalThis.ResizeObserver = originalRO;
      globalThis.requestAnimationFrame = originalRaf;
    }
  });

  it("shows over-2MB PNG alert and saves via 1-click auto-optimized JPEG (Review Focus #3)", async () => {
    const mockCtx = {
      scale: vi.fn(),
      save: vi.fn(),
      restore: vi.fn(),
      clearRect: vi.fn(),
      fillRect: vi.fn(),
      measureText: vi.fn(() => ({ width: 100 })),
      getImageData: vi.fn(() => ({ data: new Uint8ClampedArray(16) })),
    };
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockImplementation(
      (() => mockCtx) as unknown as typeof HTMLCanvasElement.prototype.getContext,
    );

    const oversizedBase64 = `data:image/png;base64,${"A".repeat(2_900_000)}`;
    const smallJpegBase64 = "data:image/jpeg;base64,SGVsbG8=";
    vi.spyOn(Konva, "Stage").mockImplementation(function (this: unknown) {
      return {
        add: vi.fn(),
        size: vi.fn(),
        batchDraw: vi.fn(),
        destroy: vi.fn(),
        toDataURL: vi.fn((opts?: { mimeType?: string }) =>
          opts?.mimeType === "image/png" ? oversizedBase64 : smallJpegBase64,
        ),
      } as unknown as Konva.Stage;
    });
    vi.spyOn(Konva, "Layer").mockImplementation(function (this: unknown) {
      return {
        add: vi.fn(),
        destroyChildren: vi.fn(),
        batchDraw: vi.fn(),
        position: vi.fn(),
        scale: vi.fn(),
        clip: vi.fn(),
        opacity: vi.fn(),
        visible: vi.fn(() => true),
        zIndex: vi.fn(),
        getNativeCanvasElement: () => ({ style: { opacity: "" } }),
      } as unknown as Konva.Layer;
    });

    mockSaveDialog.mockResolvedValue("C:\\exports\\optimized.jpg");
    const savedTargets: Array<Record<string, unknown>> = [];
    mockInvoke.mockImplementation((cmd: string, args?: unknown) => {
      if (cmd === "save_images") {
        savedTargets.push((args as { target: Record<string, unknown> }).target);
        return Promise.resolve({
          saved_count: 1,
          saved_paths: ["C:\\exports\\optimized.jpg"],
          destination: "C:\\exports\\optimized.jpg",
          failures: [],
        });
      }
      return Promise.resolve(null);
    });

    render(ThumbnailComposer, {
      props: {
        item: SAMPLE_ITEM,
        sessionId: "sess-1",
        uploadedFace: null,
        onBack: vi.fn(),
      },
    });

    // Switch export format to PNG and click Save File -> triggers over-limit warning
    await fireEvent.click(screen.getByRole("button", { name: "PNG" }));
    await fireEvent.click(screen.getByRole("button", { name: "Save File" }));

    await waitFor(() => {
      expect(
        screen.getByTestId("thumbnail-export-over-limit-alert"),
      ).toBeInTheDocument();
    });
    expect(savedTargets).toHaveLength(0);

    // 1-click Optimize as JPEG (< 2 MB) saves atomically with auto_optimize_jpeg: true
    await fireEvent.click(
      screen.getByRole("button", { name: "Optimize as JPEG (< 2 MB)" }),
    );
    await waitFor(() => {
      expect(savedTargets[0]?.mode).toBe("base64_file");
    });
    expect(savedTargets[0]?.auto_optimize_jpeg).toBe(true);
  });
});
