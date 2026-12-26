import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/svelte";
import { beforeEach, describe, expect, it } from "vitest";
import { setLocale } from "$lib/paraglide/runtime";
import { modelsStore, settingsStore } from "$lib/stores";
import type { ModelInfo } from "$lib/types/ipc";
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

describe("/settings route", () => {
  beforeEach(() => {
    localStorage.clear();
    window.location.hash = "";
    void setLocale("en", { reload: false });
    settingsStore.reset();
    modelsStore.reset();
    modelsStore.setModels(SAMPLE_MODELS);
  });

  it("renders the 4-tab shell (General, Runtime, Model, About) and keeps concurrency/cache out of General", async () => {
    render(SettingsPage);

    const generalTab = screen.getByRole("tab", { name: "General" });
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
    expect(
      within(generalRegion).queryByRole("button", {
        name: "Clear Cache & Temp Files",
      }),
    ).not.toBeInTheDocument();

    // Switch to Runtime tab
    await fireEvent.click(runtimeTab);
    expect(runtimeTab).toHaveAttribute("aria-selected", "true");
    const runtimeRegion = screen.getByRole("region", { name: "Runtime" });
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
    expect(screen.getByText("Model Storage Directory")).toBeInTheDocument();
    expect(screen.getByText("Canonical Path")).toBeInTheDocument();
    expect(
      screen.getByRole("searchbox", { name: "Search AI models" }),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("radiogroup", { name: "Quality Tier" }),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("radiogroup", { name: "Execution Provider" }),
    ).not.toBeInTheDocument();
    expect(
      screen.getByRole("article", { name: "BiRefNet-lite" }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("article", { name: "Real-ESRGAN General x4v3" }),
    ).toBeInTheDocument();

    // Switch to About tab
    await fireEvent.click(aboutTab);
    expect(aboutTab).toHaveAttribute("aria-selected", "true");
    expect(screen.getByText("Third-Party Licenses")).toBeInTheDocument();
    expect(screen.getByText(/v0\.1\.0/)).toBeInTheDocument();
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

  it("filters models using the Search input and category pills", async () => {
    window.location.hash = "#models";
    render(SettingsPage);

    await waitFor(() => {
      expect(
        screen.getByRole("button", { name: "All Models (3)" }),
      ).toHaveAttribute("aria-pressed", "true");
    });

    // Category filter pill
    await fireEvent.click(screen.getByRole("button", { name: "Upscale" }));
    expect(
      screen.getByRole("article", { name: "Real-ESRGAN General x4v3" }),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("article", { name: "BiRefNet-lite" }),
    ).not.toBeInTheDocument();

    // Back to All Models + Search input
    await fireEvent.click(
      screen.getByRole("button", { name: "All Models (3)" }),
    );
    const searchInput = screen.getByRole("searchbox", {
      name: "Search AI models",
    });
    await fireEvent.input(searchInput, { target: { value: "gguf" } });

    expect(
      screen.getByRole("article", { name: "SmolVLM-500M-Instruct (Q8_0)" }),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("article", { name: "BiRefNet-lite" }),
    ).not.toBeInTheDocument();

    // Empty search match state
    await fireEvent.input(searchInput, { target: { value: "nonexistent" } });
    expect(
      screen.getByText("No models match your current filter."),
    ).toBeInTheDocument();
  });

  it("changes canonical model_storage_dir via Change Folder and persists via update_settings", async () => {
    mockIsTauri.mockReturnValue(true);
    mockOpenDialog.mockResolvedValueOnce("D:\\AI\\Models");
    mockInvoke.mockImplementation((cmd: string, args?: unknown) => {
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

  it("wires ModelCard Download action to modelsStore", async () => {
    mockIsTauri.mockReturnValue(true);
    mockInvoke.mockImplementation((cmd: string) => {
      if (cmd === "download_model") {
        return Promise.resolve(undefined);
      }
      if (cmd === "list_models") {
        return Promise.resolve(SAMPLE_MODELS);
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
    mockInvoke.mockRejectedValueOnce({
      code: "ErrValidation",
      details: "Invalid ONNX header bytes in selected file",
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
