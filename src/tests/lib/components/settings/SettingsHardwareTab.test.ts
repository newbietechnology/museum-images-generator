import { fireEvent, render, screen } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import SettingsHardwareTab from "$lib/components/settings/SettingsHardwareTab.svelte";
import { setLocale } from "$lib/paraglide/runtime";
import type { HardwareInfo } from "$lib/types/ipc";

const SAMPLE_HW: HardwareInfo = {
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

describe("SettingsHardwareTab", () => {
  beforeEach(() => {
    void setLocale("en", { reload: false });
  });

  it("renders CPU SIMD badges, RAM/VRAM, GPU card, Execution Provider, and Model Performance", async () => {
    const onExecutionProviderChange = vi.fn();
    const onModelQualityTierChange = vi.fn();
    const onResetHardwareDefaults = vi.fn();

    render(SettingsHardwareTab, {
      props: {
        hardwareInfo: SAMPLE_HW,
        executionProvider: "auto",
        modelQualityTier: "balanced",
        onExecutionProviderChange,
        onModelQualityTierChange,
        onResetHardwareDefaults,
      },
    });

    expect(screen.getByText("Compatible")).toBeInTheDocument();
    expect(
      screen.getByText("12th Gen Intel(R) Core(TM) i5-12400F"),
    ).toBeInTheDocument();
    expect(screen.getByText("x86_64")).toBeInTheDocument();
    expect(screen.getByText("AVX2")).toBeInTheDocument();
    expect(screen.getByText("63.84 GB")).toBeInTheDocument();
    expect(screen.getByText("15.92 GB")).toBeInTheDocument();
    expect(screen.getByText("AMD Radeon RX 9060 XT")).toBeInTheDocument();
    expect(screen.getByText("Accelerated")).toBeInTheDocument();

    await fireEvent.click(screen.getByRole("radio", { name: "CPU Only" }));
    expect(onExecutionProviderChange).toHaveBeenCalledWith("cpu");

    await fireEvent.click(screen.getByRole("radio", { name: /Ultra High/i }));
    expect(onModelQualityTierChange).toHaveBeenCalledWith("ultra");

    await fireEvent.click(
      screen.getByRole("button", { name: "Reset to default" }),
    );
    expect(onResetHardwareDefaults).toHaveBeenCalledTimes(1);
  });

  it("shows incompatible CPU guidance when cpu.compatible is false", () => {
    render(SettingsHardwareTab, {
      props: {
        hardwareInfo: {
          ...SAMPLE_HW,
          cpu: { ...SAMPLE_HW.cpu, compatible: false, simdFeatures: ["SSE4.2"] },
          gpus: [],
        },
        executionProvider: "cpu",
        modelQualityTier: "eco",
        onExecutionProviderChange: vi.fn(),
        onModelQualityTierChange: vi.fn(),
        onResetHardwareDefaults: vi.fn(),
      },
    });

    expect(screen.getByText("Not Compatible")).toBeInTheDocument();
    expect(screen.getByText(/lacks AVX2 support/i)).toBeInTheDocument();
    expect(screen.getByText(/No dedicated GPU detected/i)).toBeInTheDocument();
  });
});

