import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import OptionsSidebar from "$lib/components/workspace/OptionsSidebar.svelte";
import { setLocale } from "$lib/paraglide/runtime";
import type { OutputConfig } from "$lib/types/settings";
import { mockIsTauri, mockOpenDialog } from "../../../tauri-mocks";

const baseOutputConfig: OutputConfig = {
  default_output_dir: null,
  filename_suffix: "_compressed",
  conflict_policy: "auto_rename",
};

describe("OptionsSidebar", () => {
  beforeEach(() => {
    localStorage.clear();
    void setLocale("en", { reload: false });
  });

  it("renders Output Settings, allows choosing and resetting output folder, and edits suffix", async () => {
    mockIsTauri.mockReturnValue(true);
    mockOpenDialog.mockResolvedValue("D:\\Exports\\Web");

    const onOutputConfigChange = vi.fn();
    const onProcess = vi.fn();

    const { rerender } = render(OptionsSidebar, {
      props: {
        outputConfig: baseOutputConfig,
        onOutputConfigChange,
        onProcess,
      },
    });

    expect(screen.getByText("Output Settings")).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "Same as source folder" }),
    ).toBeInTheDocument();

    await fireEvent.click(
      screen.getByRole("button", { name: "Same as source folder" }),
    );
    await waitFor(() => {
      expect(onOutputConfigChange).toHaveBeenCalledWith({
        ...baseOutputConfig,
        default_output_dir: "D:\\Exports\\Web",
      });
    });

    const suffixInput = screen.getByLabelText("Filename Suffix");
    await fireEvent.input(suffixInput, { target: { value: "_opt" } });
    expect(onOutputConfigChange).toHaveBeenCalledWith({
      ...baseOutputConfig,
      filename_suffix: "_opt",
    });

    await rerender({
      outputConfig: {
        ...baseOutputConfig,
        default_output_dir: "D:\\Exports\\Web",
      },
      onOutputConfigChange,
      onProcess,
    });

    expect(screen.getByRole("button", { name: "Web" })).toBeInTheDocument();
    await fireEvent.click(screen.getByRole("button", { name: "Reset" }));
    expect(onOutputConfigChange).toHaveBeenCalledWith({
      ...baseOutputConfig,
      default_output_dir: null,
    });

    await fireEvent.click(screen.getByRole("button", { name: "Process" }));
    expect(onProcess).toHaveBeenCalledTimes(1);
  });

  it("disables controls and primary CTA when disabled is true", () => {
    render(OptionsSidebar, {
      props: {
        outputConfig: baseOutputConfig,
        onOutputConfigChange: vi.fn(),
        onProcess: vi.fn(),
        disabled: true,
      },
    });

    expect(screen.getByRole("button", { name: "Process" })).toBeDisabled();
    expect(screen.getByLabelText("Filename Suffix")).toBeDisabled();
  });
});
