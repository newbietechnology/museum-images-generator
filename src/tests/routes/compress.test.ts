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
  mockSaveDialog,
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
      if (cmd === "save_images") {
        const target = (
          args as {
            target: {
              mode: "directory";
              source_paths: string[];
              destination_dir: string;
            };
          }
        ).target;
        return Promise.resolve({
          saved_count: target.source_paths.length,
          saved_paths: target.source_paths,
          destination: target.destination_dir,
          failures: [],
        });
      }
      return Promise.resolve(undefined);
    });

    render(CompressPage);

    // Sidebar is hidden on upload step
    expect(screen.queryByRole("group", { name: /Preset/i })).toBeNull();

    // Step 1: Upload via Pick Files
    await fireEvent.click(screen.getByRole("button", { name: /Pick Files/i }));

    await waitFor(() => {
      expect(screen.getByTestId("batch-queue-list")).toBeTruthy();
    });
    expect(screen.getAllByTestId("batch-queue-item")).toHaveLength(2);

    // Verify removed controls (Output Format, Lossless Mode, Keep original, Max Dimension, Output Settings) are omitted
    expect(screen.queryByText(/Output Format/i)).toBeNull();
    expect(screen.queryByText(/Lossless Mode/i)).toBeNull();
    expect(screen.queryByText(/Keep original if smaller/i)).toBeNull();
    expect(screen.queryByText(/Max Dimension/i)).toBeNull();
    expect(screen.queryByText(/Output Settings/i)).toBeNull();
    expect(screen.queryByLabelText(/Filename Suffix/i)).toBeNull();

    // Step 2: Switch preset to Max Compression, then adjust slider to custom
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
      expect(invokeArgs.payload.options).toEqual({
        preset: "max_compression",
        quality: 60,
        lossless: false,
        strip_metadata: true,
        max_dimension: null,
        suffix_pattern: null,
        conflict_policy: null,
      });
    });

    // Step 3: Loading progress event — sidebar is hidden during loading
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
    expect(screen.queryByRole("group", { name: /Preset/i })).toBeNull();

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
    // Top-aligned full-width result container (no max-w centering), no sidebar, no bottom strip, no Reveal/BeforeAfterSlider
    const resultContent = screen.getByTestId("compress-result-content");
    expect(resultContent.className).toContain("h-full");
    expect(resultContent.className).toContain("w-full");
    expect(resultContent.className).not.toContain("max-w-");
    expect(screen.queryByRole("group", { name: /Preset/i })).toBeNull();
    expect(screen.queryByTestId("batch-thumbnail-grid")).toBeNull();
    expect(screen.queryByRole("button", { name: /Reveal in Explorer/i })).toBeNull();
    expect(screen.queryByTestId("before-after-stage")).toBeNull();

    // Prominent above-the-image completion message & savings telemetry
    expect(screen.getByTestId("compress-savings-banner").textContent).toContain(
      "Compression Complete",
    );
    expect(
      screen.getByTestId("compress-complete-description").textContent,
    ).toContain("2 images compressed — please save your images.");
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

    // Single Save Images CTA and Process Another live inside the top banner (no duplicate bottom footer bar)
    const saveBatchButtons = screen.getAllByRole("button", {
      name: /Save Images/i,
    });
    expect(saveBatchButtons).toHaveLength(1);
    expect(
      screen.getAllByRole("button", { name: /Process Another/i }),
    ).toHaveLength(1);

    // Cancelling folder dialog is a clean no-op
    mockOpenDialog.mockResolvedValueOnce(null);
    await fireEvent.click(saveBatchButtons[0]);
    expect(
      mockInvoke.mock.calls.filter(([cmd]) => cmd === "save_images"),
    ).toHaveLength(0);

    // Selecting a destination folder saves all batch outputs via save_images
    mockOpenDialog.mockResolvedValueOnce("D:\\exports\\compressed");
    await fireEvent.click(saveBatchButtons[0]);

    await waitFor(() => {
      expect(screen.getByTestId("compress-save-feedback").textContent).toContain(
        "Saved 2 images to D:\\exports\\compressed",
      );
    });
    const saveCall = mockInvoke.mock.calls.find(
      ([cmd]) => cmd === "save_images",
    );
    expect(saveCall?.[1]).toEqual({
      target: {
        mode: "directory",
        source_paths: [
          "C:\\images\\photo1_compressed.jpg",
          "C:\\images\\photo2_compressed.png",
        ],
        destination_dir: "D:\\exports\\compressed",
      },
    });

    // Clicking Back returns to configure step and restores the sidebar and bottom thumbnail strip
    await fireEvent.click(screen.getByRole("button", { name: /^Home$/i }));
    await waitFor(() => {
      expect(screen.getByRole("group", { name: /Preset/i })).toBeTruthy();
    });
    expect(screen.getByTestId("batch-thumbnail-grid")).toBeTruthy();
    expect(screen.getAllByTestId("batch-queue-item")).toHaveLength(2);
  });

  it("removes items from batch result live, excludes removed items from save_images, and resets to upload when last item is removed", async () => {
    mockOpenDialog.mockResolvedValue([
      "C:\\images\\photo1.jpg",
      "C:\\images\\photo2.png",
    ]);
    mockSaveDialog.mockResolvedValue("D:\\exports\\photo2_only.png");

    mockInvoke.mockImplementation((cmd: string, args?: unknown) => {
      if (cmd === "list_jobs") {
        return Promise.resolve([]);
      }
      if (cmd === "get_image_info") {
        const path = (args as { path: string }).path;
        return Promise.resolve({
          width: 1200,
          height: 800,
          format: path.endsWith(".png") ? "png" : "jpeg",
          size_bytes: 1_048_576,
          has_alpha: path.endsWith(".png"),
          preview_path: path,
        });
      }
      if (cmd === "enqueue_job") {
        return Promise.resolve({ job_id: "job-cmp-remove" });
      }
      if (cmd === "save_images") {
        const target = (
          args as {
            target: {
              mode: "single_file";
              source_path: string;
              destination_path: string;
            };
          }
        ).target;
        return Promise.resolve({
          saved_count: 1,
          saved_paths: [target.destination_path],
          destination: target.destination_path,
          failures: [],
        });
      }
      return Promise.resolve(undefined);
    });

    render(CompressPage);

    await fireEvent.click(screen.getByRole("button", { name: /Pick Files/i }));
    await waitFor(() => {
      expect(screen.getAllByTestId("batch-queue-item")).toHaveLength(2);
    });

    await fireEvent.click(
      screen.getByRole("button", { name: /Compress Images/i }),
    );

    const completedEvent: JobProgressEvent = {
      job_id: "job-cmp-remove",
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
        total_compressed_bytes: 786_432,
        total_bytes_saved: 1_310_720,
        total_percent_saved: 62.5,
        items: [
          {
            input_path: "C:\\images\\photo1.jpg",
            output_path: "C:\\images\\photo1_compressed.jpg",
            format: "jpeg",
            width: 1200,
            height: 800,
            original_size_bytes: 1_048_576,
            compressed_size_bytes: 524_288,
            bytes_saved: 524_288,
            percent_saved: 50.0,
            kept_original: false,
            skipped: false,
            warnings: [],
          },
          {
            input_path: "C:\\images\\photo2.png",
            output_path: "C:\\images\\photo2_compressed.png",
            format: "png",
            width: 1200,
            height: 800,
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

    // Remove photo1.jpg from the batch result list
    await fireEvent.click(
      screen.getByRole("button", { name: /Remove photo1\.jpg from queue/i }),
    );

    // Banner recalculates live to single remaining item (photo2.png: 75%, 1 MB -> 256 KB)
    await waitFor(() => {
      expect(screen.getByTestId("compress-single-result-summary")).toBeTruthy();
    });
    expect(screen.getByTestId("compress-savings-ring").textContent).toContain(
      "75%",
    );
    expect(screen.getByTestId("compress-savings-banner").textContent).toContain(
      "1 MB → 256 KB",
    );
    expect(
      screen.getByTestId("compress-complete-description").textContent,
    ).toContain("Compression complete — please save your image.");

    // Saving now saves ONLY the remaining photo2_compressed.png via single_file mode
    await fireEvent.click(screen.getByRole("button", { name: /^Save Image$/i }));
    await waitFor(() => {
      const saveCall = mockInvoke.mock.calls.find(
        ([cmd]) => cmd === "save_images",
      );
      expect(saveCall?.[1]).toEqual({
        target: {
          mode: "single_file",
          source_path: "C:\\images\\photo2_compressed.png",
          destination_path: "D:\\exports\\photo2_only.png",
        },
      });
    });

    // Removing the last remaining card resets cleanly back to upload step
    await fireEvent.click(
      screen.getByRole("button", { name: /Remove photo2\.png from queue/i }),
    );
    await waitFor(() => {
      expect(screen.getByRole("button", { name: /Pick Files/i })).toBeTruthy();
    });
    expect(screen.queryByTestId("compress-savings-banner")).toBeNull();
  });

  it("renders top-aligned single-image result summary (no bottom strip, large preview box, or BeforeAfterSlider) and saves via Save dialog", async () => {
    mockOpenDialog.mockResolvedValue(["C:\\images\\tiny.png"]);
    mockSaveDialog.mockResolvedValue("D:\\exports\\tiny_final.png");

    mockInvoke.mockImplementation((cmd: string, args?: unknown) => {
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
      if (cmd === "save_images") {
        const target = (
          args as {
            target: {
              mode: "single_file";
              source_path: string;
              destination_path: string;
            };
          }
        ).target;
        return Promise.resolve({
          saved_count: 1,
          saved_paths: [target.destination_path],
          destination: target.destination_path,
          failures: [],
        });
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
      expect(screen.getByTestId("compress-single-result-summary")).toBeTruthy();
    });
    expect(screen.queryByTestId("compress-single-result-preview")).toBeNull();
    expect(screen.queryByTestId("before-after-stage")).toBeNull();
    expect(screen.queryByTestId("batch-thumbnail-grid")).toBeNull();
    expect(screen.queryByRole("button", { name: /Reveal in Explorer/i })).toBeNull();
    expect(
      screen.getByTestId("compress-single-result-summary").textContent,
    ).toContain("tiny.png");
    expect(
      screen.getByTestId("compress-single-result-summary").textContent,
    ).toContain("64×64");
    expect(
      screen.getByTestId("compress-complete-description").textContent,
    ).toContain("Compression complete — please save your image.");
    expect(screen.getByTestId("compress-savings-ring").textContent).toContain(
      "+25%",
    );
    expect(
      screen.getAllByText(/Output is larger than the original/i).length,
    ).toBeGreaterThan(0);

    // Single Save Image CTA (no duplicate bottom footer) + Process Another inside banner
    const saveSingleButtons = screen.getAllByRole("button", {
      name: /^Save Image$/i,
    });
    expect(saveSingleButtons).toHaveLength(1);
    expect(
      screen.getAllByRole("button", { name: /Process Another/i }),
    ).toHaveLength(1);

    // Save single image via OS Save dialog
    await fireEvent.click(saveSingleButtons[0]);

    await waitFor(() => {
      expect(screen.getByTestId("compress-save-feedback").textContent).toContain(
        "Saved image to D:\\exports\\tiny_final.png",
      );
    });
    const saveCall = mockInvoke.mock.calls.find(
      ([cmd]) => cmd === "save_images",
    );
    expect(saveCall?.[1]).toEqual({
      target: {
        mode: "single_file",
        source_path: "C:\\images\\tiny_compressed.png",
        destination_path: "D:\\exports\\tiny_final.png",
      },
    });
  });
});
