import { fireEvent, render, screen } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import RuntimeCard from "$lib/components/settings/RuntimeCard.svelte";
import { setLocale } from "$lib/paraglide/runtime";
import type { RuntimePackInfo } from "$lib/types/ipc";

const BASE_PACK: RuntimePackInfo = {
  id: "llama-cpp-rocm-win-x64",
  name: "ROCm llama.cpp (Windows)",
  format: "gguf",
  backend_type: "rocm",
  channel: "stable",
  version: "1.44.0",
  installed_version: "1.42.0",
  description: "AMD ROCm GPU pack",
  release_notes: "Improved RDNA performance and lower VRAM overhead.",
  compatibility: "compatible",
  compatibility_reason: null,
  status: "update_available",
  size_bytes: 260_046_848,
  license: "MIT",
  installed_path: "C:\\runtimes\\rocm",
  entrypoint_path: "C:\\runtimes\\rocm\\llama-cli.exe",
  is_active: true,
};

describe("RuntimeCard", () => {
  beforeEach(() => {
    void setLocale("en", { reload: false });
  });

  it("renders version transition, Active badge, Update action, and expandable Release Notes", async () => {
    const onInstall = vi.fn();
    render(RuntimeCard, {
      props: {
        pack: BASE_PACK,
        onInstall,
        onSetActive: vi.fn(),
      },
    });

    expect(screen.getByText("v1.42.0 → v1.44.0")).toBeInTheDocument();
    expect(screen.getByText("Active")).toBeInTheDocument();

    const notesBtn = screen.getByRole("button", { name: "Release Notes" });
    expect(notesBtn).toHaveAttribute("aria-expanded", "false");
    await fireEvent.click(notesBtn);
    expect(notesBtn).toHaveAttribute("aria-expanded", "true");
    expect(
      screen.getByText("Improved RDNA performance and lower VRAM overhead."),
    ).toBeInTheDocument();

    await fireEvent.click(screen.getByRole("button", { name: "Update" }));
    expect(onInstall).toHaveBeenCalledWith("llama-cpp-rocm-win-x64");
  });

  it("renders Non Compatible badge and disabled Unavailable button for incompatible packs", () => {
    render(RuntimeCard, {
      props: {
        pack: {
          ...BASE_PACK,
          id: "llama-cpp-cuda-win-x64",
          name: "CUDA llama.cpp (Windows)",
          backend_type: "cuda",
          compatibility: "non_compatible",
          compatibility_reason: "No compatible NVIDIA GPU detected.",
          status: "not_installed",
          is_active: false,
        },
        onInstall: vi.fn(),
        onSetActive: vi.fn(),
      },
    });

    expect(screen.getByText("Non Compatible")).toBeInTheDocument();
    expect(
      screen.getByText("No compatible NVIDIA GPU detected."),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "Unavailable" }),
    ).toBeDisabled();
  });

  it("renders progressbar while downloading", () => {
    render(RuntimeCard, {
      props: {
        pack: { ...BASE_PACK, status: "downloading", is_active: false },
        progress: {
          runtime_id: BASE_PACK.id,
          version: "1.44.0",
          status: "downloading",
          bytes_downloaded: 130_023_424,
          total_bytes: 260_046_848,
          speed_bps: 10_485_760,
        },
        onInstall: vi.fn(),
        onSetActive: vi.fn(),
      },
    });

    const bar = screen.getByRole("progressbar");
    expect(bar).toHaveAttribute("aria-valuenow", "50");
  });
});

