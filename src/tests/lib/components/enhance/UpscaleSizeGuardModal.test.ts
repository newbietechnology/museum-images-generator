import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import UpscaleSizeGuardModal from "$lib/components/enhance/UpscaleSizeGuardModal.svelte";
import * as m from "$lib/paraglide/messages";
import { setLocale } from "$lib/paraglide/runtime";

describe("UpscaleSizeGuardModal", () => {
  beforeEach(() => {
    void setLocale("en", { reload: false });
  });

  it("does not render dialog content when closed", () => {
    render(UpscaleSizeGuardModal, {
      props: {
        open: false,
        sourceWidth: 5000,
        sourceHeight: 3000,
        scale: 4,
        onConfirm: vi.fn(),
        onCancel: vi.fn(),
        onSwitchTo2x: vi.fn(),
      },
    });

    expect(
      screen.queryByRole("heading", { name: m.tools_enhance_size_guard_title() }),
    ).not.toBeInTheDocument();
  });

  it("displays source, estimated output, tiles, and handles Switch to 2x without triggering onCancel", async () => {
    const onConfirm = vi.fn();
    const onCancel = vi.fn();
    const onSwitchTo2x = vi.fn();

    render(UpscaleSizeGuardModal, {
      props: {
        open: true,
        sourceWidth: 5000,
        sourceHeight: 3000,
        scale: 4,
        onConfirm,
        onCancel,
        onSwitchTo2x,
      },
    });

    expect(
      await screen.findByRole("heading", {
        name: m.tools_enhance_size_guard_title(),
      }),
    ).toBeInTheDocument();
    expect(
      screen.getByText(
        m.tools_enhance_size_guard_body({ width: 20000, height: 12000 }),
      ),
    ).toBeInTheDocument();
    expect(screen.getByText("5000 × 3000 px")).toBeInTheDocument();
    expect(screen.getByText("20000 × 12000 px")).toBeInTheDocument();
    expect(
      screen.getByText(m.tools_enhance_size_guard_tiles_label({ tiles: 60 })),
    ).toBeInTheDocument();

    await fireEvent.click(
      screen.getByRole("button", {
        name: m.tools_enhance_size_guard_switch_2x(),
      }),
    );

    expect(onSwitchTo2x).toHaveBeenCalledTimes(1);
    expect(onConfirm).not.toHaveBeenCalled();
    expect(onCancel).not.toHaveBeenCalled();

    await waitFor(() => {
      expect(
        screen.queryByRole("heading", {
          name: m.tools_enhance_size_guard_title(),
        }),
      ).not.toBeInTheDocument();
    });
  });

  it("omits Switch to 2x when scale is 2 and fires onConfirm on Continue Anyway", async () => {
    const onConfirm = vi.fn();
    const onCancel = vi.fn();

    render(UpscaleSizeGuardModal, {
      props: {
        open: true,
        sourceWidth: 5000,
        sourceHeight: 3000,
        scale: 2,
        onConfirm,
        onCancel,
        onSwitchTo2x: vi.fn(),
      },
    });

    expect(
      await screen.findByRole("heading", {
        name: m.tools_enhance_size_guard_title(),
      }),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("button", {
        name: m.tools_enhance_size_guard_switch_2x(),
      }),
    ).not.toBeInTheDocument();

    await fireEvent.click(
      screen.getByRole("button", {
        name: m.tools_enhance_size_guard_continue(),
      }),
    );

    expect(onConfirm).toHaveBeenCalledTimes(1);
    expect(onCancel).not.toHaveBeenCalled();

    await waitFor(() => {
      expect(
        screen.queryByRole("heading", {
          name: m.tools_enhance_size_guard_title(),
        }),
      ).not.toBeInTheDocument();
    });
  });

  it("invokes onCancel when Cancel button or close button is clicked", async () => {
    const onCancel = vi.fn();

    const view = render(UpscaleSizeGuardModal, {
      props: {
        open: true,
        sourceWidth: 4500,
        sourceHeight: 4500,
        scale: 4,
        onConfirm: vi.fn(),
        onCancel,
      },
    });

    await fireEvent.click(
      await screen.findByRole("button", { name: m.common_action_cancel() }),
    );
    expect(onCancel).toHaveBeenCalledTimes(1);

    await waitFor(() => {
      expect(
        screen.queryByRole("heading", {
          name: m.tools_enhance_size_guard_title(),
        }),
      ).not.toBeInTheDocument();
    });
    view.unmount();

    const onEscapeCancel = vi.fn();
    render(UpscaleSizeGuardModal, {
      props: {
        open: true,
        sourceWidth: 4500,
        sourceHeight: 4500,
        scale: 4,
        onConfirm: vi.fn(),
        onCancel: onEscapeCancel,
      },
    });

    await screen.findByRole("heading", {
      name: m.tools_enhance_size_guard_title(),
    });
    await fireEvent.click(
      screen.getByRole("button", { name: m.common_action_close() }),
    );
    expect(onEscapeCancel).toHaveBeenCalledTimes(1);
  });

  it("shows Switch to 2x and computes output dimensions for 10x max scale", async () => {
    render(UpscaleSizeGuardModal, {
      props: {
        open: true,
        sourceWidth: 5000,
        sourceHeight: 3000,
        scale: 10,
        onConfirm: vi.fn(),
        onCancel: vi.fn(),
        onSwitchTo2x: vi.fn(),
      },
    });

    expect(
      await screen.findByText("50000 × 30000 px"),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", {
        name: m.tools_enhance_size_guard_switch_2x(),
      }),
    ).toBeInTheDocument();
  });
});
