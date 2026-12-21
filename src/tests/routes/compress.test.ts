import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import CompressPage from "../../routes/compress/+page.svelte";
import { setLocale } from "$lib/paraglide/runtime";
import { jobsStore } from "$lib/stores/jobs.svelte";
import { JOB_PROGRESS_EVENT, type JobProgressEvent } from "$lib/types/ipc";
import {
  emitMockTauriEvent,
  mockInvoke,
  mockIsTauri,
  mockOpenDialog,
  resetTauriMocks,
} from "../tauri-mocks";

describe("/compress route", () => {
  let unsubscribeJobs: (() => void) | null = null;

  beforeEach(() => {
    resetTauriMocks();
    jobsStore.reset();
    void setLocale("en", { reload: false });
    mockIsTauri.mockReturnValue(true);
    unsubscribeJobs = jobsStore.subscribe();
  });

  afterEach(() => {
    unsubscribeJobs?.();
    unsubscribeJobs = null;
    jobsStore.reset();
  });

  it("uploads images, configures preset, runs compress job, and displays donut savings telemetry", async () => {
    mockOpenDialog.mockResolvedValue([
      "C:\\images\\photo1.jpg",
      "C:\\images\\photo2.png",
    ]);

    mockInvoke.mockImplementation((cmd: string, args?: unknown) => {
      if (cmd === "list_jobs") {
        return Promise.resolve([]);
      }
      if (cmd === "get_image_info") {
        const path = (args as { path: string }).path;
        return Promise.resolve({
          width: 1920,
          height: 1080,
          format: path.endsWith(".png") ? "png" : "jpeg",
          size_bytes: 1_048_576,
          has_alpha: path.endsWith(".png"),
          preview_path: path,
        });
      }
      if (cmd === "enqueue_job") {
        return Promise.resolve({ job_id: "job-cmp-1" });
      }
      return Promise.resolve(undefined);
    });

    render(CompressPage);

    // Step 1: Upload via Pick Files
    await fireEvent.click(screen.getByRole("button", { name: /Pick Files/i }));

    await waitFor(() => {
      expect(screen.getByTestId("batch-queue-list")).toBeTruthy();
    });
    expect(screen.getAllByTestId("batch-queue-item")).toHaveLength(2);

    // Verify Max Dimension and per-screen Output Settings are omitted from /compress UI
    expect(screen.queryByText(/Max Dimension/i)).toBeNull();
    expect(screen.queryByText(/Output Settings/i)).toBeNull();
    expect(screen.queryByLabelText(/Filename Suffix/i)).toBeNull();

    // Step 2: Switch preset to Max Compression
    await fireEvent.click(
      screen.getByRole("button", { name: /Max Compression/i }),
    );
    expect(
      screen.getByTestId("compress-quality-value").textContent?.trim(),
    ).toBe("60%");

    // Run compress
    await fireEvent.click(
      screen.getByRole("button", { name: /Compress Images/i }),
    );

    await waitFor(() => {
      const enqueueCall = mockInvoke.mock.calls.find(
        ([cmd]) => cmd === "enqueue_job",
      );
      expect(enqueueCall).toBeDefined();
      const invokeArgs = enqueueCall?.[1] as {
        kind: string;
        payload: {
          inputs: string[];
          output_dir: string | null;
          options: Record<string, unknown>;
        };
      };
      expect(invokeArgs.kind).toBe("compress");
      expect(invokeArgs.payload.output_dir).toBeNull();
      expect(invokeArgs.payload.inputs).toEqual([
        "C:\\images\\photo1.jpg",
        "C:\\images\\photo2.png",
      ]);
      expect(invokeArgs.payload.options).toMatchObject({
        preset: "max_compression",
        quality: 60,
        strip_metadata: true,
        max_dimension: null,
        keep_original_if_smaller: true,
        suffix_pattern: null,
        conflict_policy: null,
      });
    });

    // Step 3: Loading progress event
    const runningEvent: JobProgressEvent = {
      job_id: "job-cmp-1",
      kind: "compress",
      status: "running",
      progress: 0.5,
      message_key: "common_status_processing",
      item_index: 1,
      item_total: 2,
    };
    emitMockTauriEvent(JOB_PROGRESS_EVENT, runningEvent);

    await waitFor(() => {
      expect(screen.getByRole("progressbar")).toBeTruthy();
    });

    // Step 4: Completed with batch savings telemetry
    const completedEvent: JobProgressEvent = {
      job_id: "job-cmp-1",
      kind: "compress",
      status: "completed",
      progress: 1,
      message_key: "common_status_completed",
      item_index: 2,
      item_total: 2,
      result: {
        processed_count: 2,
        skipped_count: 0,
        total_original_bytes: 2_097_152,
        total_compressed_bytes: 524_288,
        total_bytes_saved: 1_572_864,
        total_percent_saved: 75.0,
        items: [
          {
            input_path: "C:\\images\\photo1.jpg",
            output_path: "C:\\images\\photo1_compressed.jpg",
            format: "jpeg",
            width: 1920,
            height: 1080,
            original_size_bytes: 1_048_576,
            compressed_size_bytes: 262_144,
            bytes_saved: 786_432,
            percent_saved: 75.0,
            kept_original: false,
            skipped: false,
            warnings: [],
          },
          {
            input_path: "C:\\images\\photo2.png",
            output_path: "C:\\images\\photo2_compressed.png",
            format: "png",
            width: 1920,
            height: 1080,
            original_size_bytes: 1_048_576,
            compressed_size_bytes: 262_144,
            bytes_saved: 786_432,
            percent_saved: 75.0,
            kept_original: false,
            skipped: false,
            warnings: [],
          },
        ],
      },
    };
    emitMockTauriEvent(JOB_PROGRESS_EVENT, completedEvent);

    await waitFor(() => {
      expect(screen.getByTestId("compress-savings-banner")).toBeTruthy();
    });
    expect(screen.getByTestId("compress-savings-ring").textContent).toContain(
      "75%",
    );
    expect(screen.getByTestId("compress-savings-banner").textContent).toContain(
      "Your images are now 75% smaller!",
    );
    expect(screen.getByTestId("compress-savings-banner").textContent).toContain(
      "2 MB → 512 KB",
    );
    expect(
      screen.getAllByTestId("batch-item-delta")[0].textContent?.trim(),
    ).toBe("-75%");
  });

  it("renders single-image BeforeAfterSlider and warns when output is larger than original", async () => {
    mockOpenDialog.mockResolvedValue(["C:\\images\\tiny.png"]);

    mockInvoke.mockImplementation((cmd: string) => {
      if (cmd === "list_jobs") {
        return Promise.resolve([]);
      }
      if (cmd === "get_image_info") {
        return Promise.resolve({
          width: 64,
          height: 64,
          format: "png",
          size_bytes: 2048,
          has_alpha: true,
          preview_path: "C:\\images\\tiny.png",
        });
      }
      if (cmd === "enqueue_job") {
        return Promise.resolve({ job_id: "job-cmp-single" });
      }
      return Promise.resolve(undefined);
    });

    render(CompressPage);

    await fireEvent.click(screen.getByRole("button", { name: /Pick Files/i }));
    await waitFor(() => {
      expect(screen.getAllByText("tiny.png").length).toBeGreaterThan(0);
    });

    await fireEvent.click(
      screen.getByRole("button", { name: /^Compress Image$/i }),
    );

    const completedEvent: JobProgressEvent = {
      job_id: "job-cmp-single",
      kind: "compress",
      status: "completed",
      progress: 1,
      message_key: "common_status_completed",
      item_index: 1,
      item_total: 1,
      result: {
        processed_count: 1,
        skipped_count: 0,
        total_original_bytes: 2048,
        total_compressed_bytes: 2560,
        total_bytes_saved: -512,
        total_percent_saved: -25.0,
        items: [
          {
            input_path: "C:\\images\\tiny.png",
            output_path: "C:\\images\\tiny_compressed.png",
            format: "png",
            width: 64,
            height: 64,
            original_size_bytes: 2048,
            compressed_size_bytes: 2560,
            bytes_saved: -512,
            percent_saved: -25.0,
            kept_original: false,
            skipped: false,
            warnings: ["output_larger_than_original"],
          },
        ],
      },
    };
    emitMockTauriEvent(JOB_PROGRESS_EVENT, completedEvent);

    await waitFor(() => {
      expect(screen.getByTestId("before-after-stage")).toBeTruthy();
    });
    expect(screen.getByTestId("compress-savings-ring").textContent).toContain(
      "+25%",
    );
    expect(
      screen.getAllByText(/Output is larger than the original/i).length,
    ).toBeGreaterThan(0);
  });
});
