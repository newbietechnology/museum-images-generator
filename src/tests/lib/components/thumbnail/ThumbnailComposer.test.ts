import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import Konva from "konva";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import ThumbnailComposer from "$lib/components/thumbnail/ThumbnailComposer.svelte";
import { toAssetSrc } from "$lib/ipc";
import { setLocale } from "$lib/paraglide/runtime";
import { jobsStore } from "$lib/stores/jobs.svelte";
import { modelsStore } from "$lib/stores/models.svelte";
import { runtimesStore } from "$lib/stores/runtimes.svelte";
import {
  JOB_PROGRESS_EVENT,
  type JobProgressEvent,
  type ModelInfo,
  type RuntimePackInfo,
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

function makeRuntime(overrides: Partial<RuntimePackInfo>): RuntimePackInfo {
  return {
    id: "sd-cpp-vulkan-win-x64",
    name: "Vulkan stable-diffusion.cpp",
    format: "stable_diffusion",
    backend_type: "vulkan",
    channel: "stable",
    version: "b100",
    installed_version: "b100",
    description: "SD runtime",
    release_notes: "",
    compatibility: "compatible",
    compatibility_reason: null,
    status: "installed",
    size_bytes: 50_000_000,
    license: "MIT",
    installed_path: "C:\\runtimes\\sd",
    entrypoint_path: "C:\\runtimes\\sd\\sd-cli.exe",
    is_active: true,
    ...overrides,
  };
}

describe("ThumbnailComposer", () => {
  let unsubscribeJobs: (() => void) | null = null;

  beforeEach(() => {
    resetTauriMocks();
    jobsStore.reset();
    modelsStore.reset();
    runtimesStore.reset();
    void setLocale("en", { reload: false });
    mockIsTauri.mockReturnValue(true);
    unsubscribeJobs = jobsStore.subscribe();
  });

  afterEach(() => {
    unsubscribeJobs?.();
    unsubscribeJobs = null;
    jobsStore.reset();
    modelsStore.reset();
    runtimesStore.reset();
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

  it("activates AI loading cursor during Edit With AI, supports Hand (H) and Select Area (M), and forwards brush mask with FLUX generative mode", async () => {
    const pixelBuf = new Uint8ClampedArray(1280 * 720 * 4);
    pixelBuf[3] = 255;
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
      getImageData: vi.fn(() => ({ data: pixelBuf })),
    };
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockImplementation(
      (() => mockCtx) as unknown as typeof HTMLCanvasElement.prototype.getContext,
    );
    vi.spyOn(HTMLCanvasElement.prototype, "toDataURL").mockReturnValue(
      "data:image/png;base64,iVBORw0KGgo=",
    );
    vi.spyOn(Konva, "Stage").mockImplementation(function (this: unknown) {
      return {
        add: vi.fn(),
        size: vi.fn(),
        batchDraw: vi.fn(),
        destroy: vi.fn(),
        getIntersection: vi.fn(() => null),
        toDataURL: vi.fn(() => "data:image/jpeg;base64,SGVsbG8="),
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

    modelsStore.setModels([
      makeModel({
        id: "qwen3-vl-2b",
        feature: "yt_context_vlm",
        format: "gguf",
        status: "installed",
      }),
      makeModel({
        id: "flux2-klein-4b",
        feature: "yt_generative",
        format: "gguf",
        status: "installed",
      }),
    ]);
    runtimesStore.setRuntimes([
      makeRuntime({ format: "stable_diffusion", status: "installed" }),
    ]);

    const capturedCalls: Array<Record<string, unknown>> = [];
    mockInvoke.mockImplementation((cmd: string, args?: unknown) => {
      if (cmd === "enqueue_job") {
        capturedCalls.push(args as Record<string, unknown>);
        return Promise.resolve({ job_id: "ai-masked-1" });
      }
      return Promise.resolve(null);
    });

    render(ThumbnailComposer, {
      props: {
        item: SAMPLE_ITEM,
        sessionId: "sess-masked",
        uploadedFace: null,
        onBack: vi.fn(),
      },
    });

    const stageEl = screen.getByTestId("thumbnail-composer-stage");

    // Hand tool (H) switches cursor to grab and locks mask drawing
    await fireEvent.keyDown(window, { key: "h" });
    expect(stageEl).toHaveAttribute("data-tool-mode", "hand");
    expect(stageEl.className).toContain("cursor-grab");
    await fireEvent.pointerDown(stageEl, { button: 0, clientX: 50, clientY: 50 });
    expect(stageEl.className).toContain("cursor-grabbing");
    await fireEvent.pointerUp(stageEl, { button: 0, clientX: 90, clientY: 80 });
    expect(screen.queryByTestId("thumbnail-ai-selection-hint")).not.toBeInTheDocument();

    // Select Area (M) switches cursor to crosshair and commits a rectangular selection mask
    await fireEvent.keyDown(window, { key: "m" });
    expect(stageEl).toHaveAttribute("data-tool-mode", "marquee");
    expect(stageEl.className).toContain("cursor-crosshair");
    await fireEvent.pointerDown(stageEl, { button: 0, clientX: 100, clientY: 100 });
    await fireEvent.pointerMove(stageEl, { clientX: 260, clientY: 220 });
    await fireEvent.pointerUp(stageEl, { button: 0, clientX: 260, clientY: 220 });

    await waitFor(() => {
      expect(screen.getByTestId("thumbnail-ai-selection-hint")).toHaveTextContent(
        /FLUX\.2-klein-4B/i,
      );
    });

    const prompt = screen.getByLabelText("Edit With AI");
    await fireEvent.input(prompt, {
      target: { value: "Add golden glowing crown in selected area" },
    });
    await fireEvent.click(screen.getByRole("button", { name: "Generate AI" }));

    // AI loading cursor activates and tracks pointer while Cancel stays enabled
    await waitFor(() => {
      expect(stageEl).toHaveAttribute("data-ai-busy", "true");
    });
    expect(stageEl.className).toContain("cursor-wait");
    await fireEvent.pointerMove(stageEl, { clientX: 140, clientY: 160 });
    expect(screen.getByTestId("thumbnail-ai-cursor-spinner")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Cancel" })).not.toBeDisabled();

    const payload = capturedCalls[0]?.payload as {
      options?: Record<string, unknown>;
    };
    expect(payload.options?.mask_png_base64).toBe(
      "data:image/png;base64,iVBORw0KGgo=",
    );
    expect(payload.options?.generative_mode).toBe(true);

    // Complete job -> loading cursor resets cleanly
    emitMockTauriEvent(JOB_PROGRESS_EVENT, {
      job_id: "ai-masked-1",
      kind: "yt_analyze",
      status: "completed",
      progress: 1,
      message_key: "rendering_variants",
      item_index: 1,
      item_total: 1,
      result: {
        blueprint: { ...SAMPLE_ITEM.blueprint, headline: "GOLDEN CROWN!" },
        output_path: "C:\\cache\\ai_masked_1.jpg",
        width: 1280,
        height: 720,
        size_bytes: 295_000,
        model_id: "flux2-klein-4b",
        used_cpu_fallback: false,
        used_generative_mode: true,
        warnings: [],
      },
    } satisfies JobProgressEvent);

    await waitFor(() => {
      expect(stageEl).toHaveAttribute("data-ai-busy", "false");
    });
    expect(
      screen.queryByTestId("thumbnail-ai-cursor-spinner"),
    ).not.toBeInTheDocument();
  });

  it("surfaces actionable notice and preserves selection when brushed Edit With AI runs without FLUX.2-klein-4B", async () => {
    const pixelBuf = new Uint8ClampedArray(1280 * 720 * 4);
    pixelBuf[3] = 255;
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
      getImageData: vi.fn(() => ({ data: pixelBuf })),
    };
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockImplementation(
      (() => mockCtx) as unknown as typeof HTMLCanvasElement.prototype.getContext,
    );
    vi.spyOn(HTMLCanvasElement.prototype, "toDataURL").mockReturnValue(
      "data:image/png;base64,iVBORw0KGgo=",
    );
    vi.spyOn(Konva, "Stage").mockImplementation(function (this: unknown) {
      return {
        add: vi.fn(),
        size: vi.fn(),
        batchDraw: vi.fn(),
        destroy: vi.fn(),
        getIntersection: vi.fn(() => null),
        toDataURL: vi.fn(() => "data:image/jpeg;base64,SGVsbG8="),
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

    modelsStore.setModels([
      makeModel({
        id: "qwen3-vl-2b",
        feature: "yt_context_vlm",
        format: "gguf",
        status: "installed",
      }),
      // Even with a locally imported FLUX GGUF, missing stable_diffusion runtime must report not ready.
      makeModel({
        id: "flux2-klein-4b",
        feature: "yt_generative",
        format: "gguf",
        status: "installed",
      }),
      makeModel({
        id: "lama-onnx",
        feature: "erase_object",
        format: "onnx",
        status: "installed",
      }),
      makeModel({
        id: "birefnet-lite",
        feature: "remove_bg",
        format: "onnx",
        status: "installed",
      }),
    ]);

    const capturedKinds: string[] = [];
    mockInvoke.mockImplementation((cmd: string, args?: unknown) => {
      if (cmd === "enqueue_job") {
        capturedKinds.push((args as { kind: string }).kind);
        return Promise.resolve({ job_id: `job-${capturedKinds.length}` });
      }
      return Promise.resolve(null);
    });

    render(ThumbnailComposer, {
      props: {
        item: SAMPLE_ITEM,
        sessionId: "sess-fb",
        uploadedFace: null,
        onBack: vi.fn(),
      },
    });

    const stageEl = screen.getByTestId("thumbnail-composer-stage");
    await fireEvent.pointerDown(stageEl, { button: 0, clientX: 120, clientY: 120 });
    await fireEvent.pointerUp(stageEl, { button: 0, clientX: 120, clientY: 120 });

    await waitFor(() => {
      expect(screen.getByTestId("thumbnail-ai-selection-hint")).toHaveTextContent(
        /requires FLUX\.2-klein-4B/i,
      );
    });

    await fireEvent.input(screen.getByLabelText("Edit With AI"), {
      target: { value: "Add a dragon here" },
    });
    await fireEvent.click(screen.getByRole("button", { name: "Generate AI" }));

    emitMockTauriEvent(JOB_PROGRESS_EVENT, {
      job_id: "job-1",
      kind: "yt_analyze",
      status: "completed",
      progress: 1,
      message_key: "rendering_variants",
      item_index: 1,
      item_total: 1,
      result: {
        blueprint: SAMPLE_ITEM.blueprint,
        output_path: "C:\\cache\\ai_fb_1.jpg",
        width: 1280,
        height: 720,
        size_bytes: 280_000,
        model_id: "qwen3-vl-2b",
        used_cpu_fallback: false,
        used_generative_mode: false,
        warnings: ["generative_mode_unavailable_fallback"],
      },
    } satisfies JobProgressEvent);

    await waitFor(() => {
      expect(
        screen.getByTestId("thumbnail-composer-ai-notice"),
      ).toHaveTextContent(/FLUX\.2-klein-4B/i);
    });

    // Actionable recovery buttons inside the notice invoke Delete Object (JobKind::Inpaint) directly
    const notice = screen.getByTestId("thumbnail-composer-ai-notice");
    expect(
      within(notice).getByRole("button", { name: "Remove BG" }),
    ).toBeInTheDocument();
    await fireEvent.click(
      within(notice).getByRole("button", { name: "Delete Object" }),
    );
    await waitFor(() => {
      expect(capturedKinds).toContain("inpaint");
    });
  });

  it("supports Select Object (V) 1-by-1 selection, locks mask drawing, and deletes/undoes selected object", async () => {
    const pixelBuf = new Uint8ClampedArray(1280 * 720 * 4);
    pixelBuf[3] = 255;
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
      getImageData: vi.fn(() => ({ data: pixelBuf })),
    };
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockImplementation(
      (() => mockCtx) as unknown as typeof HTMLCanvasElement.prototype.getContext,
    );

    const createdLayers: Array<Record<string, unknown>> = [];
    let intersectionIndex = 2; // 2 = textLayer, 3 = faceLayer, -1 = empty canvas
    vi.spyOn(Konva, "Layer").mockImplementation(function (this: unknown) {
      const layer = {
        add: vi.fn(),
        destroyChildren: vi.fn(),
        batchDraw: vi.fn(),
        position: vi.fn(),
        scale: vi.fn(),
        clip: vi.fn(),
        opacity: vi.fn(),
        visible: vi.fn(() => true),
        listening: vi.fn(),
        zIndex: vi.fn(),
        getNativeCanvasElement: () => ({ style: { opacity: "" } }),
      };
      createdLayers.push(layer);
      return layer as unknown as Konva.Layer;
    });
    vi.spyOn(Konva, "Stage").mockImplementation(function (this: unknown) {
      return {
        add: vi.fn(),
        size: vi.fn(),
        batchDraw: vi.fn(),
        destroy: vi.fn(),
        getIntersection: vi.fn(() =>
          intersectionIndex >= 0
            ? { getLayer: () => createdLayers[intersectionIndex] }
            : null,
        ),
        toDataURL: vi.fn(() => "data:image/jpeg;base64,SGVsbG8="),
      } as unknown as Konva.Stage;
    });

    render(ThumbnailComposer, {
      props: {
        item: SAMPLE_ITEM,
        sessionId: "sess-select",
        uploadedFace: null,
        onBack: vi.fn(),
      },
    });

    const stageEl = screen.getByTestId("thumbnail-composer-stage");

    // Switch to Select Object mode via V shortcut
    await fireEvent.keyDown(window, { key: "v" });
    expect(stageEl).toHaveAttribute("data-tool-mode", "select");
    expect(stageEl.className).toContain("cursor-default");

    // Click headline -> selects headline without creating a mask stroke
    intersectionIndex = 2;
    await fireEvent.pointerDown(stageEl, { button: 0, clientX: 120, clientY: 120 });
    await fireEvent.pointerUp(stageEl, { button: 0, clientX: 120, clientY: 120 });
    expect(stageEl).toHaveAttribute("data-selected-object", "headline");
    expect(
      screen.queryByTestId("thumbnail-ai-selection-hint"),
    ).not.toBeInTheDocument();

    // Click face -> switches selection 1-by-1 to face
    intersectionIndex = 3;
    await fireEvent.pointerDown(stageEl, { button: 0, clientX: 600, clientY: 200 });
    await fireEvent.pointerUp(stageEl, { button: 0, clientX: 600, clientY: 200 });
    expect(stageEl).toHaveAttribute("data-selected-object", "face");

    // Click empty background -> deselects
    intersectionIndex = -1;
    await fireEvent.pointerDown(stageEl, { button: 0, clientX: 10, clientY: 10 });
    await fireEvent.pointerUp(stageEl, { button: 0, clientX: 10, clientY: 10 });
    expect(stageEl).toHaveAttribute("data-selected-object", "");

    // Re-select headline and delete via Delete key -> clears headline, Ctrl+Z restores it
    intersectionIndex = 2;
    await fireEvent.pointerDown(stageEl, { button: 0, clientX: 120, clientY: 120 });
    await fireEvent.keyDown(window, { key: "Delete" });
    expect(screen.getByLabelText("Headline")).toHaveValue("");
    expect(stageEl).toHaveAttribute("data-selected-object", "");

    await fireEvent.keyDown(window, { key: "z", ctrlKey: true });
    expect(screen.getByLabelText("Headline")).toHaveValue("SECRET MUSEUM VAULT");
  });

  it("displays backend-agnostic GPU error copy and surfaces raw error_message detail on ErrGpuExecution", async () => {
    modelsStore.setModels([
      makeModel({
        id: "flux2-klein-4b-q4km",
        feature: "yt_generative",
        format: "gguf",
        status: "installed",
      }),
    ]);
    runtimesStore.setRuntimes([
      makeRuntime({
        id: "sd-cpp-rocm-win-x64",
        format: "stable_diffusion",
        backend_type: "rocm",
        status: "installed",
      }),
    ]);

    mockInvoke.mockImplementation((cmd: string) => {
      if (cmd === "enqueue_job") {
        return Promise.resolve({ job_id: "job-gpu-fail" });
      }
      return Promise.resolve(null);
    });

    render(ThumbnailComposer, {
      props: {
        item: SAMPLE_ITEM,
        sessionId: "sess-gpu-err",
        uploadedFace: null,
        onBack: vi.fn(),
      },
    });

    await fireEvent.input(screen.getByLabelText("Edit With AI"), {
      target: { value: "Add cartoon fish" },
    });
    await fireEvent.click(screen.getByRole("button", { name: "Generate AI" }));

    const backendDetail =
      "stable-diffusion.cpp GPU backend 'sd-cpp-rocm-win-x64' failed (exit -1073741515)";
    emitMockTauriEvent(JOB_PROGRESS_EVENT, {
      job_id: "job-gpu-fail",
      kind: "yt_analyze",
      status: "failed",
      progress: 0.75,
      message_key: "job_failed",
      item_index: 0,
      item_total: 1,
      error_code: "ErrGpuExecution",
      error_message: backendDetail,
    });

    await waitFor(() => {
      const alert = screen.getByTestId("thumbnail-composer-op-error");
      expect(alert).not.toHaveTextContent(/DirectML/i);
      expect(alert).toHaveTextContent(/Vulkan or CPU/i);
      expect(
        screen.getByTestId("thumbnail-composer-op-error-detail"),
      ).toHaveTextContent(backendDetail);
    });
  });

  function setupKonvaLayerSpies(getIntersectionIndex: () => number) {
    const pixelBuf = new Uint8ClampedArray(1280 * 720 * 4);
    pixelBuf[3] = 255;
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
      getImageData: vi.fn(() => ({ data: pixelBuf })),
    };
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockImplementation(
      (() => mockCtx) as unknown as typeof HTMLCanvasElement.prototype.getContext,
    );

    const createdLayers: Array<Record<string, unknown>> = [];
    vi.spyOn(Konva, "Layer").mockImplementation(function (this: unknown) {
      const layer = {
        add: vi.fn(),
        destroyChildren: vi.fn(),
        batchDraw: vi.fn(),
        position: vi.fn(),
        scale: vi.fn(),
        clip: vi.fn(),
        opacity: vi.fn(),
        visible: vi.fn(() => true),
        listening: vi.fn(),
        zIndex: vi.fn(),
        getNativeCanvasElement: () => ({ style: { opacity: "" } }),
      };
      createdLayers.push(layer);
      return layer as unknown as Konva.Layer;
    });
    vi.spyOn(Konva, "Stage").mockImplementation(function (this: unknown) {
      return {
        add: vi.fn(),
        size: vi.fn(),
        batchDraw: vi.fn(),
        destroy: vi.fn(),
        getIntersection: vi.fn(() => {
          const idx = getIntersectionIndex();
          return idx >= 0 ? { getLayer: () => createdLayers[idx] } : null;
        }),
        toDataURL: vi.fn(() => "data:image/jpeg;base64,SGVsbG8="),
      } as unknown as Konva.Stage;
    });
  }

  function emitRemoveBgDone(
    jobId: string,
    inputPath: string,
    outputPath: string,
  ) {
    emitMockTauriEvent(JOB_PROGRESS_EVENT, {
      job_id: jobId,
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
        total_original_bytes: 300_000,
        total_output_bytes: 210_000,
        items: [
          {
            input_path: inputPath,
            output_path: outputPath,
            model_id: "birefnet-lite",
            output_format: "png",
            width: 800,
            height: 800,
            has_alpha: true,
            original_size_bytes: 300_000,
            output_size_bytes: 210_000,
            fallback_to_cpu: false,
            skipped: false,
            warnings: [],
          },
        ],
      },
    } satisfies JobProgressEvent);
  }

  it("removes background on selected face object without overwriting subject layer and supports Undo", async () => {
    modelsStore.setModels([
      makeModel({
        id: "birefnet-lite",
        feature: "remove_bg",
        status: "installed",
      }),
    ]);

    setupKonvaLayerSpies(() => 3); // faceLayer

    const loadedSrcs: string[] = [];
    const origSrcDesc = Object.getOwnPropertyDescriptor(
      HTMLImageElement.prototype,
      "src",
    );
    vi.spyOn(HTMLImageElement.prototype, "src", "set").mockImplementation(
      function (this: HTMLImageElement, val: string) {
        loadedSrcs.push(val);
        origSrcDesc?.set?.call(this, val);
      },
    );

    const capturedInputs: string[][] = [];
    mockInvoke.mockImplementation((cmd: string, args?: unknown) => {
      if (cmd === "enqueue_job") {
        const payload = (args as { payload: { inputs: string[] } }).payload;
        capturedInputs.push(payload.inputs);
        return Promise.resolve({ job_id: `rmbg-face-${capturedInputs.length}` });
      }
      return Promise.resolve(null);
    });

    render(ThumbnailComposer, {
      props: {
        item: SAMPLE_ITEM,
        sessionId: "sess-face-rmbg",
        uploadedFace: null,
        onBack: vi.fn(),
      },
    });

    const stageEl = screen.getByTestId("thumbnail-composer-stage");
    await fireEvent.keyDown(window, { key: "v" });
    await fireEvent.pointerDown(stageEl, { button: 0, clientX: 600, clientY: 200 });
    await fireEvent.pointerUp(stageEl, { button: 0, clientX: 600, clientY: 200 });
    expect(stageEl).toHaveAttribute("data-selected-object", "face");

    await fireEvent.click(screen.getByRole("button", { name: "Remove BG" }));
    await waitFor(() => {
      expect(capturedInputs[0]).toEqual([SAMPLE_ITEM.face_layer_path]);
    });

    const faceCutoutPath = "C:\\cache\\variant_01_face_nobg.png";
    emitRemoveBgDone(
      "rmbg-face-1",
      SAMPLE_ITEM.face_layer_path!,
      faceCutoutPath,
    );

    await waitFor(() => {
      expect(loadedSrcs).toContain(toAssetSrc(faceCutoutPath));
    });
    // Subject cutout layer must stay untouched
    expect(
      screen.queryByLabelText("Place text behind subject"),
    ).not.toBeInTheDocument();

    // Re-running Remove BG while face stays selected uses the updated faceLayer.path
    await fireEvent.click(screen.getByRole("button", { name: "Remove BG" }));
    await waitFor(() => {
      expect(capturedInputs[1]).toEqual([faceCutoutPath]);
    });
    const faceCutoutPath2 = "C:\\cache\\face_nobg_2.png";
    emitRemoveBgDone("rmbg-face-2", faceCutoutPath, faceCutoutPath2);
    await waitFor(() => {
      expect(loadedSrcs).toContain(toAssetSrc(faceCutoutPath2));
    });

    // Undo twice restores original faceLayer.path
    await fireEvent.keyDown(window, { key: "z", ctrlKey: true });
    await fireEvent.keyDown(window, { key: "z", ctrlKey: true });
    await fireEvent.click(screen.getByRole("button", { name: "Remove BG" }));
    await waitFor(() => {
      expect(capturedInputs[2]).toEqual([SAMPLE_ITEM.face_layer_path]);
    });
  });

  it("removes background on selected subject object while sidebar 1-Click Subject Cutout explicitly targets background", async () => {
    modelsStore.setModels([
      makeModel({
        id: "birefnet-lite",
        feature: "remove_bg",
        status: "installed",
      }),
    ]);

    setupKonvaLayerSpies(() => 1); // subjectLayer

    const capturedInputs: string[][] = [];
    mockInvoke.mockImplementation((cmd: string, args?: unknown) => {
      if (cmd === "enqueue_job") {
        const payload = (args as { payload: { inputs: string[] } }).payload;
        capturedInputs.push(payload.inputs);
        return Promise.resolve({ job_id: `rmbg-subj-${capturedInputs.length}` });
      }
      return Promise.resolve(null);
    });

    render(ThumbnailComposer, {
      props: {
        item: SAMPLE_ITEM,
        sessionId: "sess-subj-rmbg",
        uploadedFace: null,
        onBack: vi.fn(),
      },
    });

    // 1. Create initial subject cutout from background via sidebar button
    await fireEvent.click(
      screen.getByRole("button", { name: "1-Click Subject Cutout" }),
    );
    await waitFor(() => {
      expect(capturedInputs[0]).toEqual([SAMPLE_ITEM.background_path]);
    });
    const subjectV1 = "C:\\cache\\subject_v1.png";
    emitRemoveBgDone("rmbg-subj-1", SAMPLE_ITEM.background_path!, subjectV1);
    await waitFor(() => {
      expect(
        screen.getByLabelText("Place text behind subject"),
      ).toBeInTheDocument();
    });

    // 2. Select subject with V and click top-bar Remove BG -> targets subjectV1
    const stageEl = screen.getByTestId("thumbnail-composer-stage");
    await fireEvent.keyDown(window, { key: "v" });
    await fireEvent.pointerDown(stageEl, { button: 0, clientX: 400, clientY: 300 });
    await fireEvent.pointerUp(stageEl, { button: 0, clientX: 400, clientY: 300 });
    expect(stageEl).toHaveAttribute("data-selected-object", "subject");

    await fireEvent.click(screen.getByRole("button", { name: "Remove BG" }));
    await waitFor(() => {
      expect(capturedInputs[1]).toEqual([subjectV1]);
    });
    const subjectV2 = "C:\\cache\\subject_v2.png";
    emitRemoveBgDone("rmbg-subj-2", subjectV1, subjectV2);

    // 3. Re-click top-bar Remove BG -> uses updated subjectV2
    await waitFor(() => {
      expect(screen.getByRole("button", { name: "Remove BG" })).not.toBeDisabled();
    });
    await fireEvent.click(screen.getByRole("button", { name: "Remove BG" }));
    await waitFor(() => {
      expect(capturedInputs[2]).toEqual([subjectV2]);
    });
    emitRemoveBgDone("rmbg-subj-3", subjectV2, "C:\\cache\\subject_v3.png");
    await waitFor(() => {
      expect(
        screen.getByRole("button", { name: "1-Click Subject Cutout" }),
      ).not.toBeDisabled();
    });

    // 4. Sidebar 1-Click Subject Cutout explicitly targets background even while subject is selected
    await fireEvent.click(
      screen.getByRole("button", { name: "1-Click Subject Cutout" }),
    );
    await waitFor(() => {
      expect(capturedInputs[3]).toEqual([SAMPLE_ITEM.background_path]);
    });
  });

  it("falls back to background when Remove BG is clicked with headline selected", async () => {
    modelsStore.setModels([
      makeModel({
        id: "birefnet-lite",
        feature: "remove_bg",
        status: "installed",
      }),
    ]);

    setupKonvaLayerSpies(() => 2); // textLayer (headline)

    const capturedInputs: string[][] = [];
    mockInvoke.mockImplementation((cmd: string, args?: unknown) => {
      if (cmd === "enqueue_job") {
        const payload = (args as { payload: { inputs: string[] } }).payload;
        capturedInputs.push(payload.inputs);
        return Promise.resolve({ job_id: "rmbg-hl-1" });
      }
      return Promise.resolve(null);
    });

    render(ThumbnailComposer, {
      props: {
        item: SAMPLE_ITEM,
        sessionId: "sess-hl-rmbg",
        uploadedFace: null,
        onBack: vi.fn(),
      },
    });

    const stageEl = screen.getByTestId("thumbnail-composer-stage");
    await fireEvent.keyDown(window, { key: "v" });
    await fireEvent.pointerDown(stageEl, { button: 0, clientX: 120, clientY: 120 });
    await fireEvent.pointerUp(stageEl, { button: 0, clientX: 120, clientY: 120 });
    expect(stageEl).toHaveAttribute("data-selected-object", "headline");

    await fireEvent.click(screen.getByRole("button", { name: "Remove BG" }));
    await waitFor(() => {
      expect(capturedInputs[0]).toEqual([SAMPLE_ITEM.background_path]);
    });
    emitRemoveBgDone(
      "rmbg-hl-1",
      SAMPLE_ITEM.background_path!,
      "C:\\cache\\subject_from_hl.png",
    );
    await waitFor(() => {
      expect(
        screen.getByLabelText("Place text behind subject"),
      ).toBeInTheDocument();
    });
  });

  it("resolves Remove BG output outside $APPCACHE through get_image_info so WebView2 asset scope loads transparent face PNG", async () => {
    modelsStore.setModels([
      makeModel({
        id: "birefnet-lite",
        feature: "remove_bg",
        status: "installed",
      }),
    ]);

    setupKonvaLayerSpies(() => 3); // faceLayer

    const loadedSrcs: string[] = [];
    const origSrcDesc = Object.getOwnPropertyDescriptor(
      HTMLImageElement.prototype,
      "src",
    );
    vi.spyOn(HTMLImageElement.prototype, "src", "set").mockImplementation(
      function (this: HTMLImageElement, val: string) {
        loadedSrcs.push(val);
        origSrcDesc?.set?.call(this, val);
      },
    );

    const externalCutoutPath =
      "C:\\Users\\adams\\Downloads\\red_portrait_processed.png";
    const scopedPreviewPath =
      "C:\\Users\\adams\\AppData\\Local\\com.museum-image-generator\\previews\\face_cutout_hash.png";
    const capturedInputs: string[][] = [];
    const probedPaths: string[] = [];

    mockInvoke.mockImplementation((cmd: string, args?: unknown) => {
      if (cmd === "enqueue_job") {
        const payload = (args as { payload: { inputs: string[] } }).payload;
        capturedInputs.push(payload.inputs);
        return Promise.resolve({ job_id: `rmbg-scope-${capturedInputs.length}` });
      }
      if (cmd === "get_image_info") {
        const path = (args as { path: string }).path;
        probedPaths.push(path);
        if (path === externalCutoutPath) {
          return Promise.resolve({
            width: 800,
            height: 800,
            format: "png",
            size_bytes: 210_000,
            has_alpha: true,
            preview_path: scopedPreviewPath,
          });
        }
      }
      return Promise.resolve(null);
    });

    render(ThumbnailComposer, {
      props: {
        item: SAMPLE_ITEM,
        sessionId: "sess-scope-rmbg",
        uploadedFace: null,
        onBack: vi.fn(),
      },
    });

    const stageEl = screen.getByTestId("thumbnail-composer-stage");
    await fireEvent.keyDown(window, { key: "v" });
    await fireEvent.pointerDown(stageEl, { button: 0, clientX: 600, clientY: 200 });
    await fireEvent.pointerUp(stageEl, { button: 0, clientX: 600, clientY: 200 });
    expect(stageEl).toHaveAttribute("data-selected-object", "face");

    await fireEvent.click(screen.getByRole("button", { name: "Remove BG" }));
    await waitFor(() => {
      expect(capturedInputs[0]).toEqual([SAMPLE_ITEM.face_layer_path]);
    });

    emitRemoveBgDone(
      "rmbg-scope-1",
      SAMPLE_ITEM.face_layer_path!,
      externalCutoutPath,
    );

    await waitFor(() => {
      expect(probedPaths).toContain(externalCutoutPath);
      expect(loadedSrcs).toContain(toAssetSrc(scopedPreviewPath));
    });
    expect(loadedSrcs).not.toContain(toAssetSrc(externalCutoutPath));

    // Underlying faceLayer.path remains the real cutout file on disk for follow-up operations
    await fireEvent.click(screen.getByRole("button", { name: "Remove BG" }));
    await waitFor(() => {
      expect(capturedInputs[1]).toEqual([externalCutoutPath]);
    });
  });
});
