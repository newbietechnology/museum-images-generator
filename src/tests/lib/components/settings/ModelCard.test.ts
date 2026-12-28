import { fireEvent, render, screen } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import ModelCard from "$lib/components/settings/ModelCard.svelte";
import { setLocale } from "$lib/paraglide/runtime";
import type { ModelInfo } from "$lib/types/ipc";

function makeModel(overrides: Partial<ModelInfo> = {}): ModelInfo {
  return {
    id: "birefnet-lite",
    name: "BiRefNet-lite",
    feature: "remove_bg",
    version: "1.0.0",
    format: "onnx",
    url: "https://example.com/birefnet.onnx",
    sha256: "c".repeat(64),
    size_bytes: 114_538_221,
    license: "MIT",
    default: true,
    is_active_default: false,
    min_ram_mb: 4096,
    status: "not_installed",
    installed_path: null,
    bytes_on_disk: 0,
    ...overrides,
  };
}

describe("ModelCard component", () => {
  beforeEach(() => {
    void setLocale("en", { reload: false });
  });

  it("renders not-installed model and triggers Download action", async () => {
    const onDownload = vi.fn();
    render(ModelCard, {
      props: {
        model: makeModel(),
        onDownload,
        onPause: vi.fn(),
        onCancel: vi.fn(),
        onDelete: vi.fn(),
        onRevealLocation: vi.fn(),
        onSetDefault: vi.fn(),
      },
    });

    expect(screen.getByText("BiRefNet-lite")).toBeInTheDocument();
    expect(screen.getByText("Not Installed")).toBeInTheDocument();
    expect(screen.getByText("License: MIT")).toBeInTheDocument();
    expect(
      screen.getByText("Recommended: GPU (4+ GB VRAM)"),
    ).toBeInTheDocument();

    const downloadBtn = screen.getByRole("button", { name: "Download" });
    await fireEvent.click(downloadBtn);
    expect(onDownload).toHaveBeenCalledWith("birefnet-lite");
  });

  it("renders downloading progressbar with speed and Pause/Cancel controls", async () => {
    const onPause = vi.fn();
    const onCancel = vi.fn();
    render(ModelCard, {
      props: {
        model: makeModel({ status: "downloading" }),
        progress: {
          model_id: "birefnet-lite",
          status: "downloading",
          bytes_downloaded: 57_269_110,
          total_bytes: 114_538_221,
          speed_bps: 10_485_760,
        },
        onDownload: vi.fn(),
        onPause,
        onCancel,
        onDelete: vi.fn(),
        onRevealLocation: vi.fn(),
        onSetDefault: vi.fn(),
      },
    });

    expect(screen.getByText("Downloading (50%)")).toBeInTheDocument();
    expect(screen.getByText("10 MB/s")).toBeInTheDocument();

    const progressbar = screen.getByRole("progressbar", {
      name: "Download progress for BiRefNet-lite",
    });
    expect(progressbar).toHaveAttribute("aria-valuenow", "50");

    await fireEvent.click(screen.getByRole("button", { name: "Pause" }));
    expect(onPause).toHaveBeenCalledWith("birefnet-lite");

    await fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(onCancel).toHaveBeenCalledWith("birefnet-lite");
  });

  it("renders Resume button when download was paused with partial bytes", async () => {
    const onDownload = vi.fn();
    render(ModelCard, {
      props: {
        model: makeModel({ status: "not_installed" }),
        isPaused: true,
        progress: {
          model_id: "birefnet-lite",
          status: "cancelled",
          bytes_downloaded: 25_000_000,
          total_bytes: 100_000_000,
          speed_bps: 0,
        },
        onDownload,
        onPause: vi.fn(),
        onCancel: vi.fn(),
        onDelete: vi.fn(),
        onRevealLocation: vi.fn(),
        onSetDefault: vi.fn(),
      },
    });

    const resumeBtn = screen.getByRole("button", { name: "Resume" });
    await fireEvent.click(resumeBtn);
    expect(onDownload).toHaveBeenCalledWith("birefnet-lite");
    expect(screen.getByRole("progressbar")).toHaveAttribute(
      "aria-valuenow",
      "25",
    );
  });

  it("renders installed model with Set as Default, Reveal Location, Delete, and error alert", async () => {
    const onSetDefault = vi.fn();
    const onRevealLocation = vi.fn();
    const onDelete = vi.fn();
    render(ModelCard, {
      props: {
        model: makeModel({
          status: "installed",
          is_active_default: false,
          installed_path: "C:\\models\\birefnet-lite.onnx",
          bytes_on_disk: 114_538_221,
        }),
        errorMessage: "Model is currently in use",
        onDownload: vi.fn(),
        onPause: vi.fn(),
        onCancel: vi.fn(),
        onDelete,
        onRevealLocation,
        onSetDefault,
      },
    });

    expect(screen.getByText("Installed")).toBeInTheDocument();
    expect(screen.getByText("SHA-256 verified")).toBeInTheDocument();
    expect(screen.getByRole("alert")).toHaveTextContent(
      "Model is currently in use",
    );

    await fireEvent.click(
      screen.getByRole("button", { name: "Set as Default" }),
    );
    expect(onSetDefault).toHaveBeenCalledWith("remove_bg", "birefnet-lite");

    await fireEvent.click(
      screen.getByRole("button", { name: "Reveal Location" }),
    );
    expect(onRevealLocation).toHaveBeenCalledWith(
      "C:\\models\\birefnet-lite.onnx",
    );

    await fireEvent.click(screen.getByRole("button", { name: "Delete Model" }));
    expect(onDelete).toHaveBeenCalledWith("birefnet-lite");
  });

  it("localizes status badges and controls into Bahasa Indonesia", () => {
    void setLocale("id", { reload: false });
    render(ModelCard, {
      props: {
        model: makeModel({
          status: "installed",
          is_active_default: true,
          installed_path: "C:\\models\\birefnet-lite.onnx",
        }),
        onDownload: vi.fn(),
        onPause: vi.fn(),
        onCancel: vi.fn(),
        onDelete: vi.fn(),
        onRevealLocation: vi.fn(),
        onSetDefault: vi.fn(),
      },
    });

    expect(screen.getByText("Terpasang")).toBeInTheDocument();
    expect(screen.getByText("Default Aktif")).toBeInTheDocument();
    expect(
      screen.getByText("Disarankan: GPU (VRAM 4+ GB)"),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "Tampilkan Lokasi" }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "Hapus Model" }),
    ).toBeInTheDocument();
  });

  it("renders CPU-only core recommendation for lightweight CPU models", () => {
    render(ModelCard, {
      props: {
        model: makeModel({
          id: "yunet-face-detection",
          name: "YuNet Face Detection",
          feature: "yt_face_scoring",
          size_bytes: 232_589,
          min_ram_mb: 2048,
        }),
        onDownload: vi.fn(),
        onPause: vi.fn(),
        onCancel: vi.fn(),
        onDelete: vi.fn(),
        onRevealLocation: vi.fn(),
        onSetDefault: vi.fn(),
      },
    });

    expect(
      screen.getByText("Recommended: CPU only (2+ cores)"),
    ).toBeInTheDocument();
  });
});
