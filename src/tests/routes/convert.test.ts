import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import ConvertPage from "../../routes/convert/+page.svelte";
import { setLocale } from "$lib/paraglide/runtime";
import { jobsStore } from "$lib/stores/jobs.svelte";
import { settingsStore } from "$lib/stores/settings.svelte";
import { JOB_PROGRESS_EVENT, type JobProgressEvent } from "$lib/types/ipc";
import {
  emitMockTauriEvent,
  mockInvoke,
  mockIsTauri,
  mockOpenDialog,
  resetTauriMocks,
} from "../tauri-mocks";

async function selectTargetFormat(formatLabel: string): Promise<void> {
  const trigger = screen.getByRole("combobox", { name: /Target Format/i });
  await fireEvent.click(trigger);
  const option = await screen.findByRole("option", {
    name: new RegExp(`^${formatLabel}$`, "i"),
  });
  await fireEvent.pointerDown(option);
  await fireEvent.pointerUp(option);
}

describe("/convert route", () => {
  let unsubscribeJobs: (() => void) | null = null;

  beforeEach(() => {
    resetTauriMocks();
    jobsStore.reset();
    settingsStore.reset();
    void setLocale("en", { reload: false });
    mockIsTauri.mockReturnValue(true);
    unsubscribeJobs = jobsStore.subscribe();
  });

  afterEach(() => {
    unsubscribeJobs?.();
    unsubscribeJobs = null;
    jobsStore.reset();
    settingsStore.reset();
  });

  it("converts a batch to JPEG with alpha fill color, quality, suffix, and keep-folder-tree controls", async () => {
    mockOpenDialog.mockResolvedValue([
      "C:\\images\\icon1.png",
      "C:\\images\\icon2.webp",
    ]);

    mockInvoke.mockImplementation((cmd: string, args?: unknown) => {
      if (cmd === "list_jobs") {
        return Promise.resolve([]);
      }
      if (cmd === "get_image_info") {
        const path = (args as { path: string }).path;
        return Promise.resolve({
          width: 1200,
          height: 800,
          format: path.endsWith(".webp") ? "webp" : "png",
          size_bytes: 524_288,
          has_alpha: true,
          preview_path: path,
        });
      }
      if (cmd === "enqueue_job") {
        return Promise.resolve({ job_id: "job-cnv-jpeg" });
      }
      return Promise.resolve(undefined);
    });

    render(ConvertPage);

    // Step 1: Upload files (verify Pick Folder is also available on /convert)
    expect(
      screen.getByRole("button", { name: /Pick Folder/i }),
    ).toBeInTheDocument();
    await fireEvent.click(screen.getByRole("button", { name: /Pick Files/i }));

    await waitFor(() => {
      expect(screen.getByTestId("batch-queue-list")).toBeInTheDocument();
    });
    expect(screen.getAllByTestId("batch-queue-item")).toHaveLength(2);

    // Step 2: Switch target format to JPEG
    await selectTargetFormat("JPEG");

    // Non-alpha warning + fill color picker + quality slider appear
    expect(screen.getByTestId("convert-alpha-warning")).toHaveTextContent(
      /JPEG does not support transparency/i,
    );
    const colorInput = screen.getByLabelText(/Transparency Fill Color/i);
    await fireEvent.input(colorInput, { target: { value: "#f5efe6" } });
    expect(screen.getByTestId("convert-alpha-fill-hex")).toHaveTextContent(
      "#f5efe6",
    );

    const qualitySlider = screen.getByLabelText(/Quality/i);
    await fireEvent.input(qualitySlider, { target: { value: "92" } });
    expect(screen.getByTestId("convert-quality-value")).toHaveTextContent(
      "92%",
    );

    // Toggle Keep Folder Structure off and edit Filename Suffix
    const keepTreeCheckbox = screen.getByRole("checkbox", {
      name: /Keep Folder Structure/i,
    });
    expect(keepTreeCheckbox).toBeChecked();
    await fireEvent.click(keepTreeCheckbox);
    expect(keepTreeCheckbox).not.toBeChecked();

    const suffixInput = screen.getByLabelText(/Filename Suffix/i);
    await fireEvent.input(suffixInput, { target: { value: "_web" } });

    // Start conversion
    await fireEvent.click(
      screen.getByRole("button", { name: /Convert Images/i }),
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
      expect(invokeArgs.kind).toBe("convert");
      expect(invokeArgs.payload.inputs).toEqual([
        "C:\\images\\icon1.png",
        "C:\\images\\icon2.webp",
      ]);
      expect(invokeArgs.payload.output_dir).toBeNull();
      expect(invokeArgs.payload.options).toMatchObject({
        format: "jpeg",
        quality: 92,
        alpha_fill_color: { r: 245, g: 239, b: 230 },
        keep_folder_tree: false,
        suffix_pattern: "_web",
        conflict_policy: "auto_rename",
      });
    });

    // Step 3: Running progress
    const runningEvent: JobProgressEvent = {
      job_id: "job-cnv-jpeg",
      kind: "convert",
      status: "running",
      progress: 0.5,
      message_key: "common_status_processing",
      item_index: 1,
      item_total: 2,
    };
    emitMockTauriEvent(JOB_PROGRESS_EVENT, runningEvent);

    await waitFor(() => {
      expect(screen.getByRole("progressbar")).toBeInTheDocument();
    });

    // Step 4: Completed batch result
    const completedEvent: JobProgressEvent = {
      job_id: "job-cnv-jpeg",
      kind: "convert",
      status: "completed",
      progress: 1,
      message_key: "common_status_completed",
      item_index: 2,
      item_total: 2,
      result: {
        processed_count: 2,
        skipped_count: 0,
        total_original_bytes: 1_048_576,
        total_output_bytes: 409_600,
        items: [
          {
            input_path: "C:\\images\\icon1.png",
            output_path: "C:\\images\\icon1_web.jpg",
            source_format: "png",
            target_format: "jpeg",
            width: 1200,
            height: 800,
            original_size_bytes: 524_288,
            output_size_bytes: 204_800,
            skipped: false,
            warnings: [],
          },
          {
            input_path: "C:\\images\\icon2.webp",
            output_path: "C:\\images\\icon2_web.jpg",
            source_format: "webp",
            target_format: "jpeg",
            width: 1200,
            height: 800,
            original_size_bytes: 524_288,
            output_size_bytes: 204_800,
            skipped: false,
            warnings: [],
          },
        ],
      },
    };
    emitMockTauriEvent(JOB_PROGRESS_EVENT, completedEvent);

    await waitFor(() => {
      expect(screen.getByText(/2 of 2 files completed/i)).toBeInTheDocument();
    });
    expect(screen.getByText("png → jpeg")).toBeInTheDocument();
    expect(screen.getByText("webp → jpeg")).toBeInTheDocument();
  });

  it("configures multi-resolution .ico size checkboxes and renders single-file ICO result metadata", async () => {
    mockOpenDialog.mockResolvedValue(["C:\\images\\app-logo.png"]);

    mockInvoke.mockImplementation((cmd: string) => {
      if (cmd === "list_jobs") {
        return Promise.resolve([]);
      }
      if (cmd === "get_image_info") {
        return Promise.resolve({
          width: 512,
          height: 512,
          format: "png",
          size_bytes: 131_072,
          has_alpha: true,
          preview_path: "C:\\images\\app-logo.png",
        });
      }
      if (cmd === "enqueue_job") {
        return Promise.resolve({ job_id: "job-cnv-ico" });
      }
      return Promise.resolve(undefined);
    });

    render(ConvertPage);

    await fireEvent.click(screen.getByRole("button", { name: /Pick Files/i }));
    await waitFor(() => {
      expect(screen.getAllByText("app-logo.png").length).toBeGreaterThan(0);
    });

    await selectTargetFormat("ICO");

    expect(screen.getByTestId("convert-ico-sizes-group")).toBeInTheDocument();

    // Default checked sizes: 16, 32, 48, 256; check 64 and uncheck 256
    const size64 = screen.getByRole("checkbox", { name: "64×64" });
    const size256 = screen.getByRole("checkbox", { name: "256×256" });
    expect(size64).not.toBeChecked();
    expect(size256).toBeChecked();

    await fireEvent.click(size64);
    await fireEvent.click(size256);

    expect(size64).toBeChecked();
    expect(size256).not.toBeChecked();

    await fireEvent.click(
      screen.getByRole("button", { name: /^Convert Image$/i }),
    );

    await waitFor(() => {
      const enqueueCall = mockInvoke.mock.calls.find(
        ([cmd]) => cmd === "enqueue_job",
      );
      expect(enqueueCall).toBeDefined();
      const invokeArgs = enqueueCall?.[1] as {
        kind: string;
        payload: { options: Record<string, unknown> };
      };
      expect(invokeArgs.kind).toBe("convert");
      expect(invokeArgs.payload.options.format).toBe("ico");
      expect(invokeArgs.payload.options.ico_sizes).toEqual([16, 32, 48, 64]);
    });

    const completedEvent: JobProgressEvent = {
      job_id: "job-cnv-ico",
      kind: "convert",
      status: "completed",
      progress: 1,
      message_key: "common_status_completed",
      item_index: 1,
      item_total: 1,
      result: {
        processed_count: 1,
        skipped_count: 0,
        total_original_bytes: 131_072,
        total_output_bytes: 28_672,
        items: [
          {
            input_path: "C:\\images\\app-logo.png",
            output_path: "C:\\images\\app-logo_processed.ico",
            source_format: "png",
            target_format: "ico",
            width: 512,
            height: 512,
            original_size_bytes: 131_072,
            output_size_bytes: 28_672,
            ico_sizes: [16, 32, 48, 64],
            skipped: false,
            warnings: [],
          },
        ],
      },
    };
    emitMockTauriEvent(JOB_PROGRESS_EVENT, completedEvent);

    await waitFor(() => {
      expect(screen.getByTestId("convert-single-result")).toBeInTheDocument();
    });
    expect(screen.getByTestId("convert-result-format-badge")).toHaveTextContent(
      /PNG\s*→\s*ICO/,
    );
    expect(screen.getByTestId("convert-result-ico-sizes")).toHaveTextContent(
      "16, 32, 48, 64 px",
    );
  });

  it("queues a picked folder and expands folder conversion results cleanly", async () => {
    mockOpenDialog.mockResolvedValue("D:\\Catalog\\Products");

    mockInvoke.mockImplementation((cmd: string) => {
      if (cmd === "list_jobs") {
        return Promise.resolve([]);
      }
      if (cmd === "enqueue_job") {
        return Promise.resolve({ job_id: "job-cnv-folder" });
      }
      return Promise.resolve(undefined);
    });

    render(ConvertPage);

    await fireEvent.click(screen.getByRole("button", { name: /Pick Folder/i }));

    await waitFor(() => {
      expect(screen.getByTestId("batch-queue-list")).toBeInTheDocument();
    });
    expect(screen.getByText("Products")).toBeInTheDocument();

    await fireEvent.click(
      screen.getByRole("button", { name: /Convert Images/i }),
    );

    await waitFor(() => {
      const enqueueCall = mockInvoke.mock.calls.find(
        ([cmd]) => cmd === "enqueue_job",
      );
      expect(enqueueCall).toBeDefined();
      const invokeArgs = enqueueCall?.[1] as {
        payload: { inputs: string[]; options: Record<string, unknown> };
      };
      expect(invokeArgs.payload.inputs).toEqual(["D:\\Catalog\\Products"]);
      expect(invokeArgs.payload.options.keep_folder_tree).toBe(true);
    });

    emitMockTauriEvent(JOB_PROGRESS_EVENT, {
      job_id: "job-cnv-folder",
      kind: "convert",
      status: "completed",
      progress: 1,
      message_key: "common_status_completed",
      item_index: 2,
      item_total: 2,
      result: {
        processed_count: 2,
        skipped_count: 0,
        total_original_bytes: 400_000,
        total_output_bytes: 320_000,
        items: [
          {
            input_path: "D:\\Catalog\\Products\\shoe.jpg",
            output_path: "D:\\Out\\Products\\shoe.png",
            source_format: "jpeg",
            target_format: "png",
            width: 800,
            height: 800,
            original_size_bytes: 200_000,
            output_size_bytes: 160_000,
            skipped: false,
          },
          {
            input_path: "D:\\Catalog\\Products\\sub\\bag.gif",
            output_path: "D:\\Out\\Products\\sub\\bag.png",
            source_format: "gif",
            target_format: "png",
            width: 800,
            height: 800,
            original_size_bytes: 200_000,
            output_size_bytes: 160_000,
            skipped: false,
            warnings: ["animated_gif_first_frame_only"],
          },
        ],
      },
    } satisfies JobProgressEvent);

    await waitFor(() => {
      expect(screen.getAllByTestId("batch-queue-item")).toHaveLength(2);
    });
    expect(screen.getByText("shoe.jpg")).toBeInTheDocument();
    expect(screen.getByText("bag.gif")).toBeInTheDocument();
    expect(
      screen.getAllByText(/Animated GIF detected/i).length,
    ).toBeGreaterThan(0);
  });
});
