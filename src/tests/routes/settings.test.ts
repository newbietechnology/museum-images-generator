import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/svelte";
import { beforeEach, describe, expect, it } from "vitest";
import { setLocale } from "$lib/paraglide/runtime";
import { modelsStore, runtimesStore, settingsStore } from "$lib/stores";
import type { HardwareInfo, ModelInfo, RuntimePackInfo } from "$lib/types/ipc";
import SettingsPage from "../../routes/settings/+page.svelte";
import {
  mockInvoke,
  mockIsTauri,
  mockOpenDialog,
  mockRevealItemInDir,
} from "../tauri-mocks";

const SAMPLE_MODELS: ModelInfo[] = [
  {
    id: "birefnet-lite",
    name: "BiRefNet-lite",
    feature: "remove_bg",
    version: "de15b22ba131",
    format: "onnx",
    url: "https://example.com/birefnet.onnx",
    sha256: "a".repeat(64),
    size_bytes: 114_538_221,
    license: "MIT",
    default: true,
    is_active_default: true,
    min_ram_mb: 4096,
    status: "installed",
    installed_path: "C:\\models\\birefnet-lite.onnx",
    bytes_on_disk: 114_538_221,
  },
  {
    id: "realesr-general-x4v3",
    name: "Real-ESRGAN General x4v3",
    feature: "upscale",
    version: "c6a971706797",
    format: "onnx",
    url: "https://example.com/realesr.onnx",
    sha256: "b".repeat(64),
    size_bytes: 4_866_417,
    license: "BSD-3-Clause",
    default: true,
    is_active_default: true,
    min_ram_mb: 4096,
    status: "not_installed",
    installed_path: null,
    bytes_on_disk: 0,
  },
  {
    id: "smolvlm-500m-instruct",
    name: "SmolVLM-500M-Instruct (Q8_0)",
    feature: "yt_context_vlm",
    version: "72e986006ef5",
    format: "gguf",
    url: "https://example.com/smolvlm.gguf",
    sha256: "c".repeat(64),
    size_bytes: 436_806_912,
    license: "Apache-2.0",
    default: true,
    is_active_default: true,
    min_ram_mb: 4096,
    status: "not_installed",
    installed_path: null,
    bytes_on_disk: 0,
  },
];

const SAMPLE_RUNTIMES: RuntimePackInfo[] = [
  {
    id: "llama-cpp-rocm-win-x64",
    name: "ROCm llama.cpp (Windows)",
    format: "gguf",
    backend_type: "rocm",
    channel: "stable",
    version: "1.44.0",
    installed_version: "1.42.0",
    description: "AMD ROCm GPU pack for local VLM analysis.",
    release_notes: "Faster ROCm kernels.",
    compatibility: "compatible",
    compatibility_reason: null,
    status: "update_available",
    size_bytes: 260_046_848,
    license: "MIT",
    installed_path: "C:\\runtimes\\rocm",
    entrypoint_path: "C:\\runtimes\\rocm\\llama-cli.exe",
    is_active: true,
  },
  {
    id: "llama-cpp-cpu-win-x64",
    name: "CPU llama.cpp (Windows)",
    format: "gguf",
    backend_type: "cpu",
    channel: "stable",
    version: "1.44.0",
    installed_version: "1.44.0",
    description: "Universal x86_64 CPU fallback pack.",
    release_notes: "AVX2 optimizations.",
    compatibility: "compatible",
    compatibility_reason: null,
    status: "installed",
    size_bytes: 88_080_384,
    license: "MIT",
    installed_path: "C:\\runtimes\\cpu",
    entrypoint_path: "C:\\runtimes\\cpu\\llama-cli.exe",
    is_active: false,
  },
  {
    id: "llama-cpp-cuda-win-x64",
    name: "CUDA llama.cpp (Windows)",
    format: "gguf",
    backend_type: "cuda",
    channel: "stable",
    version: "1.44.0",
    installed_version: null,
    description: "NVIDIA CUDA 12 pack.",
    release_notes: "CUDA 12.6 support.",
    compatibility: "non_compatible",
    compatibility_reason: "No compatible NVIDIA GPU detected.",
    status: "not_installed",
    size_bytes: 432_013_312,
    license: "MIT",
    installed_path: null,
    entrypoint_path: null,
    is_active: false,
  },
];

const SAMPLE_HARDWARE: HardwareInfo = {
  os: "windows",
  arch: "x86_64",
  logicalCores: 12,
  totalMemoryMb: 65_372,
  gpuName: "AMD Radeon RX 9060 XT",
  cpu: {
    name: "12th Gen Intel(R) Core(TM) i5-12400F",
    arch: "x86_64",
    logicalCores: 12,
    simdFeatures: ["AVX", "AVX2"],
    compatible: true,
  },
  ramMb: 65_372,
  vramMb: 16_302,
  gpus: [
    {
      name: "AMD Radeon RX 9060 XT",
      vendor: "amd",
      vramMb: 16_302,
      hardwareAccelerated: true,
    },
  ],
  directmlAvailable: true,
  recommendedProvider: "direct_ml",
  activeEp: "auto",
};

describe("/settings route", () => {
  beforeEach(() => {
    localStorage.clear();
    window.location.hash = "";
    void setLocale("en", { reload: false });
    settingsStore.reset();
    modelsStore.reset();
    runtimesStore.reset();
    modelsStore.setModels(SAMPLE_MODELS);
    runtimesStore.setRuntimes(SAMPLE_RUNTIMES);
  });

  it("renders the 5-tab shell (General, Hardware, Runtime, Model, About)", async () => {
    render(SettingsPage);

    const generalTab = screen.getByRole("tab", { name: "General" });
    const hardwareTab = screen.getByRole("tab", { name: "Hardware" });
    const runtimeTab = screen.getByRole("tab", { name: "Runtime" });
    const modelTab = screen.getByRole("tab", { name: "Model" });
    const aboutTab = screen.getByRole("tab", { name: "About" });

    expect(generalTab).toHaveAttribute("aria-selected", "true");
    const generalRegion = screen.getByRole("region", { name: "General" });
    expect(
      within(generalRegion).getByRole("radiogroup", { name: "Theme" }),
    ).toBeInTheDocument();
    expect(
      within(generalRegion).queryByRole("combobox", {
        name: "Max Concurrent Jobs",
      }),
    ).not.toBeInTheDocument();

    // Switch to Hardware tab
    await fireEvent.click(hardwareTab);
    expect(hardwareTab).toHaveAttribute("aria-selected", "true");
    const hardwareRegion = screen.getByRole("region", { name: "Hardware" });
    expect(
      within(hardwareRegion).getByRole("radiogroup", {
        name: "Execution Provider",
      }),
    ).toBeInTheDocument();
    expect(
      within(hardwareRegion).queryByRole("radiogroup", { name: "Quality Tier" }),
    ).not.toBeInTheDocument();

    // Switch to Runtime tab
    await fireEvent.click(runtimeTab);
    expect(runtimeTab).toHaveAttribute("aria-selected", "true");
    const runtimeRegion = screen.getByRole("region", { name: "Runtime" });
    expect(
      within(runtimeRegion).getByText("Runtime Selections"),
    ).toBeInTheDocument();
    expect(
      within(runtimeRegion).getByRole("searchbox", {
        name: "Search runtime packs",
      }),
    ).toBeInTheDocument();
    expect(
      within(runtimeRegion).getByRole("combobox", {
        name: "Max Concurrent Jobs",
      }),
    ).toBeInTheDocument();
    expect(
      within(runtimeRegion).getByRole("button", {
        name: "Clear Cache & Temp Files",
      }),
    ).toBeInTheDocument();

    // Switch to Model tab
    await fireEvent.click(modelTab);
    expect(modelTab).toHaveAttribute("aria-selected", "true");
    const modelRegion = screen.getByRole("region", { name: "Model" });
    expect(
      within(modelRegion).getByText("Model Storage Directory"),
    ).toBeInTheDocument();
    expect(
      within(modelRegion).getByRole("radiogroup", { name: "Quality Tier" }),
    ).toBeInTheDocument();
    expect(
      within(modelRegion).getByRole("article", { name: "BiRefNet-lite" }),
    ).toBeInTheDocument();

    // Switch to About tab
    await fireEvent.click(aboutTab);
    expect(aboutTab).toHaveAttribute("aria-selected", "true");
    expect(screen.getByText("Third-Party Licenses")).toBeInTheDocument();
  });

  it("loads Hardware diagnostics via get_hardware_info and persists Execution Provider & Quality Tier", async () => {
    mockIsTauri.mockReturnValue(true);
    mockInvoke.mockImplementation((cmd: string, args?: unknown) => {
      if (cmd === "get_hardware_info") {
        return Promise.resolve(SAMPLE_HARDWARE);
      }
      if (cmd === "update_settings") {
        const patch = (args as { patch?: { execution_provider?: string } })
          ?.patch;
        return Promise.resolve({
          ...settingsStore.settings,
          execution_provider: patch?.execution_provider ?? "auto",
        });
      }
      if (cmd === "list_models") {
        return Promise.resolve(SAMPLE_MODELS);
      }
      if (cmd === "list_runtimes") {
        return Promise.resolve(SAMPLE_RUNTIMES);
      }
      return Promise.resolve(undefined);
    });

    window.location.hash = "#hardware";
    render(SettingsPage);

    await waitFor(() => {
      expect(screen.getByRole("tab", { name: "Hardware" })).toHaveAttribute(
        "aria-selected",
        "true",
      );
      expect(
        screen.getByText("12th Gen Intel(R) Core(TM) i5-12400F"),
      ).toBeInTheDocument();
    });

    expect(screen.getByText("AVX2")).toBeInTheDocument();
    expect(screen.getByText("63.84 GB")).toBeInTheDocument();
    expect(screen.getByText("AMD Radeon RX 9060 XT")).toBeInTheDocument();

    await fireEvent.click(screen.getByRole("radio", { name: "CPU Only" }));
    await waitFor(() => {
      expect(mockInvoke).toHaveBeenCalledWith("update_settings", {
        patch: { execution_provider: "cpu" },
      });
    });

    await fireEvent.click(screen.getByRole("tab", { name: "Model" }));
    await fireEvent.click(screen.getByRole("radio", { name: /^Eco\b/i }));
    expect(settingsStore.modelQualityTier).toBe("eco");
    expect(localStorage.getItem("mig:model-quality-tier")).toBe("eco");
  });

  it("filters runtimes, toggles auto-update, switches channel, and checks runtime updates", async () => {
    mockIsTauri.mockReturnValue(true);
    mockInvoke.mockImplementation((cmd: string, args?: unknown) => {
      if (cmd === "get_hardware_info") {
        return Promise.resolve(SAMPLE_HARDWARE);
      }
      if (cmd === "list_runtimes") {
        return Promise.resolve(SAMPLE_RUNTIMES);
      }
      if (cmd === "update_settings") {
        const patch = (args as { patch?: Record<string, unknown> })?.patch;
        return Promise.resolve({
          ...settingsStore.settings,
          ...patch,
        });
      }
      if (cmd === "check_runtime_updates") {
        return Promise.resolve([
          {
            runtime_id: "llama-cpp-rocm-win-x64",
            name: "ROCm llama.cpp (Windows)",
            backend_type: "rocm",
            channel: "beta",
            installed_version: "1.42.0",
            latest_version: "1.44.0",
            update_available: true,
            release_notes: "Faster ROCm kernels.",
            size_bytes: 260_046_848,
            compatibility: "compatible",
          },
        ]);
      }
      return Promise.resolve(undefined);
    });

    window.location.hash = "#runtime";
    render(SettingsPage);

    await waitFor(() => {
      expect(screen.getByRole("tab", { name: "Runtime" })).toHaveAttribute(
        "aria-selected",
        "true",
      );
    });

    const runtimeRegion = screen.getByRole("region", { name: "Runtime" });
    expect(
      within(runtimeRegion).getByRole("article", {
        name: "CUDA llama.cpp (Windows)",
      }),
    ).toBeInTheDocument();

    // Compatible only filter hides CUDA
    const compatibleSwitch = within(runtimeRegion).getByRole("switch", {
      name: "Compatible only",
    });
    await fireEvent.click(compatibleSwitch);
    expect(
      within(runtimeRegion).queryByRole("article", {
        name: "CUDA llama.cpp (Windows)",
      }),
    ).not.toBeInTheDocument();

    // Search filters down to CPU pack
    const searchInput = within(runtimeRegion).getByRole("searchbox", {
      name: "Search runtime packs",
    });
    await fireEvent.input(searchInput, { target: { value: "fallback" } });
    expect(
      within(runtimeRegion).getByRole("article", {
        name: "CPU llama.cpp (Windows)",
      }),
    ).toBeInTheDocument();
    expect(
      within(runtimeRegion).queryByRole("article", {
        name: "ROCm llama.cpp (Windows)",
      }),
    ).not.toBeInTheDocument();

    // Toggle auto-update
    const autoUpdateSwitch = within(runtimeRegion).getByRole("switch", {
      name: "Auto-update selected Runtime Extension Packs",
    });
    await fireEvent.click(autoUpdateSwitch);
    await waitFor(() => {
      expect(mockInvoke).toHaveBeenCalledWith("update_settings", {
        patch: { runtime_auto_update: false },
      });
    });

    // Switch channel to Beta + Check for Updates
    await fireEvent.click(
      within(runtimeRegion).getByRole("radio", { name: "Beta" }),
    );
    await waitFor(() => {
      expect(mockInvoke).toHaveBeenCalledWith("update_settings", {
        patch: { runtime_update_channel: "beta" },
      });
    });

    await fireEvent.click(
      within(runtimeRegion).getByRole("button", { name: "Check for Updates" }),
    );
    await waitFor(() => {
      expect(mockInvoke).toHaveBeenCalledWith("check_runtime_updates", {
        channel: "beta",
      });
      expect(within(runtimeRegion).getByRole("status")).toHaveTextContent(
        "1 runtime update(s) available.",
      );
    });
  });

  it("opens directly to the Model tab when navigating to /settings#models", async () => {
    window.location.hash = "#models";
    render(SettingsPage);

    await waitFor(() => {
      expect(screen.getByRole("tab", { name: "Model" })).toHaveAttribute(
        "aria-selected",
        "true",
      );
    });
    expect(screen.getByText("AI Provider & Local Models")).toBeInTheDocument();
  });

  it("changes canonical model_storage_dir via Change Folder and persists via update_settings", async () => {
    mockIsTauri.mockReturnValue(true);
    mockOpenDialog.mockResolvedValueOnce("D:\\AI\\Models");
    mockInvoke.mockImplementation((cmd: string, args?: unknown) => {
      if (cmd === "get_hardware_info") {
        return Promise.resolve(SAMPLE_HARDWARE);
      }
      if (cmd === "update_settings") {
        const patch = (args as { patch?: { model_storage_dir?: string } })
          ?.patch;
        return Promise.resolve({
          ...settingsStore.settings,
          model_storage_dir: patch?.model_storage_dir ?? null,
        });
      }
      if (cmd === "list_models") {
        return Promise.resolve(SAMPLE_MODELS);
      }
      if (cmd === "list_runtimes") {
        return Promise.resolve(SAMPLE_RUNTIMES);
      }
      return Promise.resolve(undefined);
    });

    window.location.hash = "#models";
    render(SettingsPage);

    await waitFor(() => {
      expect(
        screen.getByRole("button", { name: "Change Folder" }),
      ).toBeInTheDocument();
    });

    await fireEvent.click(
      screen.getByRole("button", { name: "Change Folder" }),
    );

    await waitFor(() => {
      expect(mockInvoke).toHaveBeenCalledWith("update_settings", {
        patch: { model_storage_dir: "D:\\AI\\Models" },
      });
      expect(screen.getByText("D:\\AI\\Models")).toBeInTheDocument();
      expect(screen.getByRole("status")).toHaveTextContent(
        "Model storage directory updated.",
      );
    });
  });

  it("clears temporary cache and updates max concurrent jobs from the Runtime tab", async () => {
    mockIsTauri.mockReturnValue(true);
    mockInvoke.mockImplementation((cmd: string, args?: unknown) => {
      if (cmd === "get_hardware_info") {
        return Promise.resolve(SAMPLE_HARDWARE);
      }
      if (cmd === "clear_cache") {
        return Promise.resolve(2_097_152);
      }
      if (cmd === "update_settings") {
        const patch = (args as { patch?: { max_concurrent_jobs?: number } })
          ?.patch;
        return Promise.resolve({
          ...settingsStore.settings,
          max_concurrent_jobs: patch?.max_concurrent_jobs ?? 2,
        });
      }
      if (cmd === "list_models") {
        return Promise.resolve(SAMPLE_MODELS);
      }
      if (cmd === "list_runtimes") {
        return Promise.resolve(SAMPLE_RUNTIMES);
      }
      return Promise.resolve(undefined);
    });

    window.location.hash = "#runtime";
    render(SettingsPage);

    await waitFor(() => {
      expect(screen.getByRole("tab", { name: "Runtime" })).toHaveAttribute(
        "aria-selected",
        "true",
      );
    });

    const runtimeRegion = screen.getByRole("region", { name: "Runtime" });
    const clearBtn = within(runtimeRegion).getByRole("button", {
      name: "Clear Cache & Temp Files",
    });
    await fireEvent.click(clearBtn);

    await waitFor(() => {
      expect(mockInvoke).toHaveBeenCalledWith("clear_cache");
      expect(within(runtimeRegion).getByRole("status")).toHaveTextContent(
        "Cleared 2 MB of temporary cache files.",
      );
    });

    const concurrencyTrigger = within(runtimeRegion).getByRole("combobox", {
      name: "Max Concurrent Jobs",
    });
    expect(concurrencyTrigger).toHaveTextContent("2 parallel job(s)");

    await fireEvent.click(concurrencyTrigger);
    const fourJobsOption = await screen.findByRole("option", {
      name: "4 parallel job(s)",
    });
    await fireEvent.pointerDown(fourJobsOption);
    await fireEvent.pointerUp(fourJobsOption);

    await waitFor(() => {
      expect(mockInvoke).toHaveBeenCalledWith("update_settings", {
        patch: { max_concurrent_jobs: 4 },
      });
    });
    expect(settingsStore.maxConcurrentJobs).toBe(4);
  });

  it("wires ModelCard Download and Reveal Location actions", async () => {
    mockIsTauri.mockReturnValue(true);
    mockInvoke.mockImplementation((cmd: string) => {
      if (cmd === "get_hardware_info") {
        return Promise.resolve(SAMPLE_HARDWARE);
      }
      if (cmd === "download_model") {
        return Promise.resolve(undefined);
      }
      if (cmd === "list_models") {
        return Promise.resolve(SAMPLE_MODELS);
      }
      if (cmd === "list_runtimes") {
        return Promise.resolve(SAMPLE_RUNTIMES);
      }
      return Promise.resolve(undefined);
    });

    window.location.hash = "#models";
    render(SettingsPage);

    await waitFor(() => {
      expect(
        screen.getAllByRole("button", { name: "Download" })[0],
      ).toBeInTheDocument();
    });

    await fireEvent.click(
      screen.getAllByRole("button", { name: "Download" })[0],
    );

    await waitFor(() => {
      expect(mockInvoke).toHaveBeenCalledWith("download_model", {
        modelId: "realesr-general-x4v3",
      });
    });

    await fireEvent.click(
      screen.getByRole("button", { name: "Reveal Location" }),
    );
    await waitFor(() => {
      expect(mockRevealItemInDir).toHaveBeenCalledWith(
        "C:\\models\\birefnet-lite.onnx",
      );
    });
  });

  it("filters Import Local Model picker by feature format and shows validation detail in a single alert", async () => {
    mockIsTauri.mockReturnValue(true);
    mockOpenDialog.mockResolvedValueOnce("D:\\imports\\bad.onnx");
    mockInvoke.mockImplementation((cmd: string) => {
      if (cmd === "get_hardware_info") {
        return Promise.resolve(SAMPLE_HARDWARE);
      }
      if (cmd === "import_model") {
        return Promise.reject(
          Object.assign(new Error("Validation error"), {
            code: "ErrValidation",
            details: "Invalid ONNX header bytes in selected file",
          }),
        );
      }
      return Promise.resolve(undefined);
    });

    window.location.hash = "#models";
    render(SettingsPage);

    await waitFor(() => {
      expect(
        screen.getByRole("button", { name: "Import Local Model" }),
      ).toBeInTheDocument();
    });

    await fireEvent.click(
      screen.getByRole("button", { name: "Import Local Model" }),
    );
    await fireEvent.click(
      screen.getByRole("button", { name: "Choose .onnx File" }),
    );

    await waitFor(() => {
      expect(mockOpenDialog).toHaveBeenCalledWith(
        expect.objectContaining({
          directory: false,
          multiple: false,
          filters: [{ name: "ONNX Model", extensions: ["onnx"] }],
        }),
      );
      const alerts = screen.getAllByRole("alert");
      expect(alerts).toHaveLength(1);
      expect(alerts[0]).toHaveTextContent(
        "Invalid ONNX header bytes in selected file",
      );
    });
  });
});
