import { describe, expect, it } from "vitest";
import {
  IpcAppError,
  cancelJob,
  cancelModelDownload,
  checkRuntimeUpdates,
  clearCache,
  deleteModel,
  downloadModel,
  enqueueJob,
  getHardwareInfo,
  getImageInfo,
  importModel,
  installRuntime,
  isIpcAppError,
  listJobs,
  listModels,
  listRuntimes,
  logFrontendError,
  normalizeIpcError,
  resolveAppError,
  revealInExplorer,
  safeInvoke,
  setActiveRuntime,
  setDefaultModel,
  submitSupportTicket,
  updateYtdlp,
  ytDownloadOfficialThumbnail,
  ytFetchMetadata,
  ytGenerateVideoTitles,
} from "$lib/ipc/client";
import * as m from "$lib/paraglide/messages";
import type {
  HardwareInfo,
  ImageInfo,
  JobHandle,
  JobSummary,
  KnownAppErrorCode,
  ModelInfo,
  RuntimePackInfo,
  RuntimeUpdateInfo,
  SupportTicketRequest,
  SupportTicketResponse,
} from "$lib/types/ipc";
import type { YtMetadata } from "$lib/types/thumbnail";
import {
  mockInvoke,
  mockIsTauri,
  mockRevealItemInDir,
} from "../../tauri-mocks";

describe("IPC client — error normalization & safeInvoke", () => {
  it("maps every known Rust AppError code to localized message & recovery text", () => {
    const cases: Array<{
      code: KnownAppErrorCode;
      details?: string | { needed_mb: number };
      expectedMessage: string;
      expectedRecovery: string;
    }> = [
      {
        code: "ErrImageDecode",
        details: "corrupt header",
        expectedMessage: m.errors_image_decode_message(),
        expectedRecovery: m.errors_image_decode_recovery(),
      },
      {
        code: "ErrOutputNotWritable",
        details: "C:\\locked",
        expectedMessage: m.errors_output_not_writable_message(),
        expectedRecovery: m.errors_output_not_writable_recovery(),
      },
      {
        code: "ErrModelMissing",
        details: "BiRefNet-lite",
        expectedMessage: m.errors_model_missing_message({
          model: "BiRefNet-lite",
        }),
        expectedRecovery: m.errors_model_missing_recovery(),
      },
      {
        code: "ErrModelChecksum",
        details: "birefnet-lite",
        expectedMessage: m.errors_model_checksum_message(),
        expectedRecovery: m.errors_model_checksum_recovery(),
      },
      {
        code: "ErrDiskSpace",
        details: { needed_mb: 512 },
        expectedMessage: m.errors_disk_space_message({ neededMb: 512 }),
        expectedRecovery: m.errors_disk_space_recovery(),
      },
      {
        code: "ErrGpuExecution",
        details: "DXGI_ERROR_DEVICE_REMOVED",
        expectedMessage: m.errors_gpu_execution_message(),
        expectedRecovery: m.errors_gpu_execution_recovery(),
      },
      {
        code: "ErrYtUnavailable",
        details: "private video",
        expectedMessage: m.errors_yt_unavailable_message(),
        expectedRecovery: m.errors_yt_unavailable_recovery(),
      },
      {
        code: "ErrNetworkOffline",
        expectedMessage: m.errors_network_offline_message(),
        expectedRecovery: m.errors_network_offline_recovery(),
      },
      {
        code: "ErrCancelled",
        expectedMessage: m.errors_cancelled_message(),
        expectedRecovery: m.errors_cancelled_recovery(),
      },
      {
        code: "ErrValidation",
        details: "job_id must not be empty",
        expectedMessage: m.errors_validation_message(),
        expectedRecovery: m.errors_validation_recovery(),
      },
      {
        code: "ErrSupportSubmit",
        details: "HTTP 503",
        expectedMessage: m.errors_support_submit_message(),
        expectedRecovery: m.errors_support_submit_recovery(),
      },
    ];

    for (const testCase of cases) {
      const resolved = resolveAppError(testCase.code, testCase.details);
      expect(resolved.code).toBe(testCase.code);
      expect(resolved.message).toBe(testCase.expectedMessage);
      expect(resolved.recovery).toBe(testCase.expectedRecovery);
      expect(resolved.details).toEqual(testCase.details);
    }
  });

  it("falls back to ErrUnknown for unrecognized codes, strings, and plain Errors", () => {
    const unknownCode = resolveAppError("ErrSomethingNew", "extra");
    expect(unknownCode.code).toBe("ErrUnknown");
    expect(unknownCode.message).toBe(m.errors_unknown_message());
    expect(unknownCode.recovery).toBe(m.errors_unknown_recovery());

    const fromString = normalizeIpcError("raw rejection string");
    expect(isIpcAppError(fromString)).toBe(true);
    expect(fromString.code).toBe("ErrUnknown");
    expect(fromString.details).toBe("raw rejection string");

    const fromJsonString = normalizeIpcError(
      JSON.stringify({ code: "ErrDiskSpace", details: { needed_mb: 256 } }),
    );
    expect(fromJsonString.code).toBe("ErrDiskSpace");
    expect(fromJsonString.message).toBe(
      m.errors_disk_space_message({ neededMb: 256 }),
    );

    const fromError = normalizeIpcError(new Error("boom"));
    expect(fromError.code).toBe("ErrUnknown");
    expect(fromError.details).toBe("boom");
  });

  it("wraps invoke rejections in IpcAppError via safeInvoke", async () => {
    mockInvoke.mockRejectedValueOnce({
      code: "ErrModelMissing",
      details: "RealESRGAN_x4plus",
    });

    await expect(safeInvoke("enqueue_job", { kind: "upscale" })).rejects.toThrow(
      IpcAppError,
    );

    mockInvoke.mockRejectedValueOnce({
      code: "ErrModelMissing",
      details: "RealESRGAN_x4plus",
    });

    try {
      await safeInvoke("enqueue_job", { kind: "upscale" });
      expect.unreachable("Expected safeInvoke to throw");
    } catch (err) {
      expect(isIpcAppError(err)).toBe(true);
      if (isIpcAppError(err)) {
        expect(err.code).toBe("ErrModelMissing");
        expect(err.message).toBe(
          m.errors_model_missing_message({ model: "RealESRGAN_x4plus" }),
        );
        expect(err.recovery).toBe(m.errors_model_missing_recovery());
      }
    }
  });
});

describe("IPC client — typed job, image & support commands", () => {
  it("invokes enqueue_job, cancel_job, and list_jobs with exact Tauri argument names", async () => {
    const handle: JobHandle = { job_id: "job-42" };
    mockInvoke.mockResolvedValueOnce(handle);

    const result = await enqueueJob("compress", {
      inputs: ["C:\\photos\\a.jpg"],
      output_dir: "C:\\out",
      options: { quality: 82 },
    });

    expect(mockInvoke).toHaveBeenCalledWith("enqueue_job", {
      kind: "compress",
      payload: {
        inputs: ["C:\\photos\\a.jpg"],
        output_dir: "C:\\out",
        options: { quality: 82 },
      },
    });
    expect(result).toEqual(handle);

    mockInvoke.mockResolvedValueOnce(true);
    const cancelled = await cancelJob("job-42");
    expect(mockInvoke).toHaveBeenCalledWith("cancel_job", { jobId: "job-42" });
    expect(cancelled).toBe(true);

    const summaries: JobSummary[] = [
      {
        job_id: "job-42",
        kind: "compress",
        status: "running",
        progress: 0.5,
        message_key: "common_job_status_running",
        item_index: 1,
        item_total: 2,
      },
    ];
    mockInvoke.mockResolvedValueOnce(summaries);
    const jobs = await listJobs();
    expect(mockInvoke).toHaveBeenCalledWith("list_jobs");
    expect(jobs).toEqual(summaries);
  });

  it("invokes get_image_info and submit_support_ticket with typed payloads", async () => {
    const info: ImageInfo = {
      width: 1920,
      height: 1080,
      format: "png",
      size_bytes: 204800,
      has_alpha: true,
      preview_path: "C:\\cache\\previews\\abc.webp",
    };
    mockInvoke.mockResolvedValueOnce(info);

    const fetched = await getImageInfo("C:\\photos\\hero.png");
    expect(mockInvoke).toHaveBeenCalledWith("get_image_info", {
      path: "C:\\photos\\hero.png",
    });
    expect(fetched).toEqual(info);

    const request: SupportTicketRequest = {
      email: "curator@museum.org",
      description: "Batch export paused on item 3",
      activeRoute: "/compress",
      includeLog: true,
      activeLanguage: "en",
      activeTheme: "dark",
    };
    const response: SupportTicketResponse = {
      ticketId: "TKT-001",
      mode: "mock",
    };
    mockInvoke.mockResolvedValueOnce(response);

    const submitted = await submitSupportTicket(request);
    expect(mockInvoke).toHaveBeenCalledWith("submit_support_ticket", {
      request,
    });
    expect(submitted).toEqual(response);
  });
});

describe("IPC client — clearCache & revealInExplorer", () => {
  it("invokes the Rust clear_cache command and returns bytes freed", async () => {
    mockInvoke.mockResolvedValueOnce(4096);

    const bytesFreed = await clearCache();

    expect(mockInvoke).toHaveBeenCalledWith("clear_cache");
    expect(bytesFreed).toBe(4096);
  });

  it("reveals a single file path via tauri-plugin-opener when inside Tauri", async () => {
    mockIsTauri.mockReturnValue(true);

    await revealInExplorer("  C:\\Users\\curator\\output_compressed.webp  ");

    expect(mockRevealItemInDir).toHaveBeenCalledTimes(1);
    expect(mockRevealItemInDir).toHaveBeenCalledWith(
      "C:\\Users\\curator\\output_compressed.webp",
    );
  });

  it("reveals multiple file paths via tauri-plugin-opener when inside Tauri", async () => {
    mockIsTauri.mockReturnValue(true);

    await revealInExplorer([
      " C:\\exports\\a.png ",
      "C:\\exports\\b.png",
    ]);

    expect(mockRevealItemInDir).toHaveBeenCalledTimes(1);
    expect(mockRevealItemInDir).toHaveBeenCalledWith([
      "C:\\exports\\a.png",
      "C:\\exports\\b.png",
    ]);
  });

  it("is a safe no-op outside the Tauri runtime for valid paths", async () => {
    mockIsTauri.mockReturnValue(false);

    await revealInExplorer("C:\\exports\\preview.png");

    expect(mockRevealItemInDir).not.toHaveBeenCalled();
  });

  it("rejects empty paths, empty arrays, and paths containing null bytes", async () => {
    mockIsTauri.mockReturnValue(true);

    await expect(revealInExplorer("")).rejects.toThrow("must not be empty");
    await expect(revealInExplorer("   ")).rejects.toThrow("must not be empty");
    await expect(revealInExplorer("C:\\bad\0path.png")).rejects.toThrow(
      "null byte",
    );
    await expect(revealInExplorer([])).rejects.toThrow("At least one path");
    await expect(revealInExplorer(["C:\\ok.png", "  "])).rejects.toThrow(
      "must not be empty",
    );

    expect(mockRevealItemInDir).not.toHaveBeenCalled();
  });
});

describe("IPC client — logFrontendError & safeInvoke error logging", () => {
  it("forwards frontend errors to log_frontend_error inside Tauri", async () => {
    mockIsTauri.mockReturnValue(true);
    mockInvoke.mockResolvedValueOnce(undefined);

    await logFrontendError({
      level: "WARN",
      source: "window.error",
      route: "/compress",
      message: "Canvas resize warning",
    });

    expect(mockInvoke).toHaveBeenCalledTimes(1);
    expect(mockInvoke).toHaveBeenCalledWith("log_frontend_error", {
      level: "WARN",
      source: "window.error",
      route: "/compress",
      message: "Canvas resize warning",
    });
  });

  it("is a no-op outside Tauri or for blank messages", async () => {
    mockIsTauri.mockReturnValue(false);
    await logFrontendError({
      source: "window.error",
      message: "Ignored in browser",
    });

    mockIsTauri.mockReturnValue(true);
    await logFrontendError({
      source: "window.error",
      message: "   ",
    });

    expect(mockInvoke).not.toHaveBeenCalled();
  });

  it("swallows backend logging failures and guards against re-entrant loops", async () => {
    mockIsTauri.mockReturnValue(true);

    let resolveFirst!: () => void;
    mockInvoke.mockImplementationOnce(
      () =>
        new Promise<void>((resolve) => {
          resolveFirst = resolve;
        }),
    );

    const first = logFrontendError({
      source: "window.error",
      route: "/settings",
      message: "First error",
    });
    const reentrant = logFrontendError({
      source: "window.error",
      route: "/settings",
      message: "Second re-entrant error",
    });

    resolveFirst();
    await Promise.all([first, reentrant]);

    expect(mockInvoke).toHaveBeenCalledTimes(1);

    mockInvoke.mockRejectedValueOnce(new Error("disk full"));
    await expect(
      logFrontendError({
        source: "window.error",
        route: "/settings",
        message: "Error while disk full",
      }),
    ).resolves.toBeUndefined();
  });

  it("routes safeInvoke failures to log_frontend_error without looping", async () => {
    mockIsTauri.mockReturnValue(true);
    mockInvoke
      .mockRejectedValueOnce({
        code: "ErrImageDecode",
        details: "bad png header",
      })
      .mockResolvedValueOnce(undefined);

    await expect(getImageInfo("C:\\broken.png")).rejects.toThrow(IpcAppError);

    expect(mockInvoke).toHaveBeenCalledTimes(2);
    expect(mockInvoke).toHaveBeenNthCalledWith(2, "log_frontend_error", {
      level: "ERROR",
      source: "ipc:get_image_info",
      route: "/",
      message: `[ErrImageDecode] ${m.errors_image_decode_message()} (bad png header)`,
    });

    mockInvoke.mockClear();
    mockInvoke.mockRejectedValueOnce(new Error("logger failed"));
    await expect(safeInvoke("log_frontend_error")).rejects.toThrow(IpcAppError);
    expect(mockInvoke).toHaveBeenCalledTimes(1);
  });
});

describe("IPC client — model manager command wrappers", () => {
  it("invokes list_models, download_model, cancel_model_download, delete_model, and set_default_model", async () => {
    const sampleModels: ModelInfo[] = [
      {
        id: "birefnet-lite",
        name: "BiRefNet-lite",
        feature: "remove_bg",
        version: "de15b22ba131",
        format: "onnx",
        url: "https://huggingface.co/onnx-community/BiRefNet_lite-ONNX/resolve/main/onnx/model_fp16.onnx",
        sha256: "d39b897ceb16ae654c1731f3dba0cf9b368d9cae74b5a57459b455cc8bfec402",
        size_bytes: 114538221,
        license: "MIT",
        default: true,
        is_active_default: true,
        min_ram_mb: 4096,
        status: "not_installed",
        installed_path: null,
        bytes_on_disk: 0,
      },
    ];

    mockInvoke.mockResolvedValueOnce(sampleModels);
    await expect(listModels()).resolves.toEqual(sampleModels);
    expect(mockInvoke).toHaveBeenLastCalledWith("list_models");

    mockInvoke.mockResolvedValueOnce(undefined);
    await expect(downloadModel("birefnet-lite")).resolves.toBeUndefined();
    expect(mockInvoke).toHaveBeenLastCalledWith("download_model", {
      modelId: "birefnet-lite",
    });

    mockInvoke.mockResolvedValueOnce(true);
    await expect(cancelModelDownload("birefnet-lite")).resolves.toBe(true);
    expect(mockInvoke).toHaveBeenLastCalledWith("cancel_model_download", {
      modelId: "birefnet-lite",
    });

    mockInvoke.mockResolvedValueOnce(undefined);
    await expect(deleteModel("birefnet-lite")).resolves.toBeUndefined();
    expect(mockInvoke).toHaveBeenLastCalledWith("delete_model", {
      modelId: "birefnet-lite",
    });

    mockInvoke.mockResolvedValueOnce(undefined);
    await expect(
      setDefaultModel("remove_bg", "birefnet-lite"),
    ).resolves.toBeUndefined();
    expect(mockInvoke).toHaveBeenLastCalledWith("set_default_model", {
      feature: "remove_bg",
      modelId: "birefnet-lite",
    });
  });

  it("normalizes ErrModelChecksum and ErrDiskSpace from downloadModel", async () => {
    mockIsTauri.mockReturnValue(false);

    mockInvoke.mockRejectedValueOnce({
      code: "ErrModelChecksum",
      details: "birefnet-lite",
    });
    await expect(downloadModel("birefnet-lite")).rejects.toMatchObject({
      code: "ErrModelChecksum",
      message: m.errors_model_checksum_message(),
    });

    mockInvoke.mockRejectedValueOnce({
      code: "ErrDiskSpace",
      details: { needed_mb: 256 },
    });
    await expect(downloadModel("birefnet-lite")).rejects.toMatchObject({
      code: "ErrDiskSpace",
      message: m.errors_disk_space_message({ neededMb: 256 }),
    });
  });

  it("invokes get_hardware_info and import_model with typed payloads", async () => {
    const hardware: HardwareInfo = {
      os: "windows",
      arch: "x86_64",
      logicalCores: 16,
      totalMemoryMb: 32768,
      gpuName: "NVIDIA GeForce RTX 4070",
      cpu: {
        name: "AMD Ryzen 7 5800X",
        arch: "x86_64",
        logicalCores: 16,
        simdFeatures: ["x86_64", "AVX", "AVX2"],
        compatible: true,
      },
      ramMb: 32768,
      vramMb: 12288,
      gpus: [
        {
          name: "NVIDIA GeForce RTX 4070",
          vendor: "nvidia",
          vramMb: 12288,
          hardwareAccelerated: true,
        },
      ],
      directmlAvailable: true,
      recommendedProvider: "direct_ml",
      activeEp: "direct_ml",
    };

    mockInvoke.mockResolvedValueOnce(hardware);
    await expect(getHardwareInfo()).resolves.toEqual(hardware);
    expect(mockInvoke).toHaveBeenLastCalledWith("get_hardware_info");

    const imported: ModelInfo = {
      id: "local-custom-birefnet-12345678",
      name: "custom-birefnet",
      feature: "remove_bg",
      version: "local",
      format: "onnx",
      url: "",
      sha256: "a".repeat(64),
      size_bytes: 1048576,
      license: "Local Import",
      default: false,
      is_active_default: false,
      min_ram_mb: 0,
      status: "installed",
      installed_path: "D:\\AI\\Models\\local-custom-birefnet-12345678.onnx",
      bytes_on_disk: 1048576,
    };

    mockInvoke.mockResolvedValueOnce(imported);
    await expect(
      importModel("remove_bg", "C:\\Downloads\\custom-birefnet.onnx"),
    ).resolves.toEqual(imported);
    expect(mockInvoke).toHaveBeenLastCalledWith("import_model", {
      feature: "remove_bg",
      sourcePath: "C:\\Downloads\\custom-birefnet.onnx",
    });

    mockIsTauri.mockReturnValue(false);
    mockInvoke.mockRejectedValueOnce({
      code: "ErrValidation",
      details: "Invalid ONNX file",
    });
    await expect(
      importModel("remove_bg", "C:\\Downloads\\bad.onnx"),
    ).rejects.toMatchObject({
      code: "ErrValidation",
      message: m.errors_validation_message(),
    });
  });

  it("invokes runtime plugin IPC commands with typed payloads", async () => {
    const pack: RuntimePackInfo = {
      id: "llama-cpp-cpu-win-x64",
      name: "CPU llama.cpp (Windows)",
      format: "gguf",
      backend_type: "cpu",
      channel: "stable",
      version: "b5420",
      installed_version: "b5420",
      description: "CPU runtime pack",
      release_notes: "Initial release",
      compatibility: "compatible",
      compatibility_reason: null,
      status: "installed",
      size_bytes: 52_428_800,
      license: "MIT",
      installed_path: "C:\\AppData\\runtimes\\llama-cpp-cpu-win-x64\\b5420",
      entrypoint_path:
        "C:\\AppData\\runtimes\\llama-cpp-cpu-win-x64\\b5420\\llama-server.exe",
      is_active: true,
    };

    mockInvoke.mockResolvedValueOnce([pack]);
    await expect(listRuntimes("stable")).resolves.toEqual([pack]);
    expect(mockInvoke).toHaveBeenLastCalledWith("list_runtimes", {
      channel: "stable",
    });

    mockInvoke.mockResolvedValueOnce([pack]);
    await expect(listRuntimes()).resolves.toEqual([pack]);
    expect(mockInvoke).toHaveBeenLastCalledWith("list_runtimes", {});

    mockInvoke.mockResolvedValueOnce(pack);
    await expect(installRuntime(pack.id, "beta")).resolves.toEqual(pack);
    expect(mockInvoke).toHaveBeenLastCalledWith("install_runtime", {
      runtimeId: pack.id,
      channel: "beta",
    });

    const updatedSettings = {
      theme: "system" as const,
      locale: "en" as const,
      font_size: "md" as const,
      execution_provider: "auto" as const,
      model_storage_dir: "C:\\AppData\\models",
      default_models: {},
      active_runtimes: { gguf: pack.id },
      runtime_update_channel: "stable" as const,
      runtime_auto_update: true,
      output: {
        default_output_dir: null,
        filename_suffix: "_processed",
        conflict_policy: "auto_rename" as const,
      },
      max_concurrent_jobs: 2,
    };
    mockInvoke.mockResolvedValueOnce(updatedSettings);
    await expect(setActiveRuntime("gguf", pack.id)).resolves.toEqual(
      updatedSettings,
    );
    expect(mockInvoke).toHaveBeenLastCalledWith("set_active_runtime", {
      runtimeFormat: "gguf",
      runtimeId: pack.id,
    });

    const updates: RuntimeUpdateInfo[] = [
      {
        runtime_id: pack.id,
        name: pack.name,
        backend_type: "cpu",
        channel: "beta",
        installed_version: "b5420",
        latest_version: "b5510-beta",
        update_available: true,
        release_notes: "Beta update",
        size_bytes: pack.size_bytes,
        compatibility: "compatible",
      },
    ];
    mockInvoke.mockResolvedValueOnce(updates);
    await expect(checkRuntimeUpdates("beta")).resolves.toEqual(updates);
    expect(mockInvoke).toHaveBeenLastCalledWith("check_runtime_updates", {
      channel: "beta",
    });
  });

  it("invokes yt_fetch_metadata and yt_download_official_thumbnail with typed payloads", async () => {
    const metadata: YtMetadata = {
      id: "dQw4w9WgXcQ",
      title: "Museum Gallery Walkthrough",
      description: "Restored wing overview",
      duration_sec: 612,
      chapters: [{ title: "Intro", start_time_sec: 0, end_time_sec: 45 }],
      captions_available: true,
      caption_languages: ["en", "id"],
      thumbnails: [
        {
          quality: "maxres",
          url: "https://i.ytimg.com/vi/dQw4w9WgXcQ/maxresdefault.jpg",
          width: 1280,
          height: 720,
        },
      ],
    };

    mockInvoke.mockResolvedValueOnce(metadata);
    await expect(
      ytFetchMetadata("https://youtu.be/dQw4w9WgXcQ"),
    ).resolves.toEqual(metadata);
    expect(mockInvoke).toHaveBeenLastCalledWith("yt_fetch_metadata", {
      url: "https://youtu.be/dQw4w9WgXcQ",
    });

    mockInvoke.mockResolvedValueOnce("C:\\out\\dQw4w9WgXcQ_maxres.jpg");
    await expect(
      ytDownloadOfficialThumbnail(
        "https://youtu.be/dQw4w9WgXcQ",
        "maxres",
        "C:\\out",
      ),
    ).resolves.toBe("C:\\out\\dQw4w9WgXcQ_maxres.jpg");
    expect(mockInvoke).toHaveBeenLastCalledWith(
      "yt_download_official_thumbnail",
      {
        url: "https://youtu.be/dQw4w9WgXcQ",
        quality: "maxres",
        outputDir: "C:\\out",
      },
    );

    mockIsTauri.mockReturnValue(false);
    mockInvoke.mockRejectedValueOnce({
      code: "ErrYtUnavailable",
      details: "YouTube video is private",
    });
    await expect(
      ytFetchMetadata("https://youtu.be/dQw4w9WgXcQ"),
    ).rejects.toMatchObject({
      code: "ErrYtUnavailable",
      message: m.errors_yt_unavailable_message(),
    });

    mockInvoke.mockRejectedValueOnce({
      code: "ErrNetworkOffline",
    });
    await expect(
      ytDownloadOfficialThumbnail(
        "https://youtu.be/dQw4w9WgXcQ",
        "hq",
        "C:\\out",
      ),
    ).rejects.toMatchObject({
      code: "ErrNetworkOffline",
      message: m.errors_network_offline_message(),
    });

    mockInvoke.mockResolvedValueOnce("2026.12.31");
    await expect(updateYtdlp()).resolves.toBe("2026.12.31");
    expect(mockInvoke).toHaveBeenLastCalledWith("update_ytdlp");

    mockInvoke.mockRejectedValueOnce({
      code: "ErrModelChecksum",
      details: "yt-dlp.exe",
    });
    await expect(updateYtdlp()).rejects.toMatchObject({
      code: "ErrModelChecksum",
      message: m.errors_model_checksum_message(),
    });

    mockInvoke.mockResolvedValueOnce([
      "Kamera 5 Juta Terbaik 2026!",
      "Jangan Beli Kamera Sebelum Nonton Ini",
      "Tes Low Light Kamera Murah",
    ]);
    await expect(
      ytGenerateVideoTitles("sess-1", "WAJIB TONTON!", "id"),
    ).resolves.toEqual([
      "Kamera 5 Juta Terbaik 2026!",
      "Jangan Beli Kamera Sebelum Nonton Ini",
      "Tes Low Light Kamera Murah",
    ]);
    expect(mockInvoke).toHaveBeenLastCalledWith("yt_generate_video_titles", {
      sessionId: "sess-1",
      thumbnailHeadline: "WAJIB TONTON!",
      language: "id",
    });
  });
});
