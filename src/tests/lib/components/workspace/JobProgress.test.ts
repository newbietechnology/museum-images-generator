import { createRawSnippet } from "svelte";
import { fireEvent, render, screen } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import JobProgress from "$lib/components/workspace/JobProgress.svelte";
import ToolLoadingStep from "$lib/components/workspace/ToolLoadingStep.svelte";
import { setLocale } from "$lib/paraglide/runtime";
import type { JobProgressEvent } from "$lib/types/ipc";

function makeJob(overrides: Partial<JobProgressEvent> = {}): JobProgressEvent {
  return {
    job_id: "job-1",
    kind: "upscale",
    status: "running",
    progress: 0.64,
    message_key: "common_status_processing",
    item_index: 12,
    item_total: 20,
    ...overrides,
  };
}

describe("JobProgress & ToolLoadingStep", () => {
  beforeEach(() => {
    localStorage.clear();
    void setLocale("en", { reload: false });
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("renders progressbar ARIA, item/tile counters, elapsed duration, and handles Cancel click", async () => {
    const onCancel = vi.fn();

    render(JobProgress, {
      props: {
        job: makeJob({
          message_params: { tile_current: 4, tile_total: 16 },
        }),
        elapsedSeconds: 8,
        onCancel,
      },
    });

    const bar = screen.getByRole("progressbar", { name: "Processing…" });
    expect(bar).toHaveAttribute("aria-valuemin", "0");
    expect(bar).toHaveAttribute("aria-valuemax", "100");
    expect(bar).toHaveAttribute("aria-valuenow", "64");

    expect(screen.getByText("64%")).toBeInTheDocument();
    expect(screen.getByText("Item 12 / 20 · Tile 4 / 16")).toBeInTheDocument();
    expect(screen.getByText("Elapsed 00:08")).toBeInTheDocument();
    expect(screen.getByText("Press Esc to cancel")).toBeInTheDocument();

    const cancelButton = screen.getByRole("button", { name: "Cancel" });
    await fireEvent.click(cancelButton);

    expect(onCancel).toHaveBeenCalledTimes(1);
    expect(
      screen.getByRole("button", { name: "Cancelling…" }),
    ).toBeDisabled();
  });

  it("cancels on Escape key press and increments automatic elapsed timer while running", async () => {
    vi.useFakeTimers();
    const onCancel = vi.fn();

    render(JobProgress, {
      props: {
        job: makeJob({ progress: 0.25 }),
        onCancel,
      },
    });

    expect(screen.getByText("Elapsed 00:00")).toBeInTheDocument();
    await vi.advanceTimersByTimeAsync(3000);
    expect(screen.getByText("Elapsed 00:03")).toBeInTheDocument();

    await fireEvent.keyDown(window, { key: "Escape" });
    expect(onCancel).toHaveBeenCalledTimes(1);
  });

  it("renders ToolLoadingStep wrapper with optional backdrop and hides Cancel when terminal", () => {
    const backdropSnippet = createRawSnippet(() => ({
      render: () => `<div data-testid="loading-backdrop">Preview</div>`,
    }));

    render(ToolLoadingStep, {
      props: {
        job: makeJob({ status: "completed", progress: 1 }),
        onCancel: vi.fn(),
        children: backdropSnippet,
      },
    });

    expect(screen.getByTestId("loading-backdrop")).toBeInTheDocument();
    expect(screen.getByText("Completed")).toBeInTheDocument();
    expect(screen.getByText("100%")).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Cancel" }),
    ).not.toBeInTheDocument();
  });

  it("renders job_upscale_tile tile/total params once without duplicating item counters", () => {
    render(JobProgress, {
      props: {
        job: makeJob({
          message_key: "job_upscale_tile",
          message_params: { tile: 4, total: 16, label: "Tile 4/16" },
          item_index: 4,
          item_total: 16,
          progress: 0.25,
        }),
        elapsedSeconds: 5,
      },
    });

    expect(screen.getByText("25%")).toBeInTheDocument();
    expect(screen.getByText("Tile 4 / 16")).toBeInTheDocument();
    expect(screen.queryByText(/Item 4 \/ 16/)).not.toBeInTheDocument();
  });
});
