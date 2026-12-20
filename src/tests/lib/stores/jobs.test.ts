import { beforeEach, describe, expect, it } from "vitest";
import { createJobsStore } from "$lib/stores/jobs.svelte";
import {
  JOB_PROGRESS_EVENT,
  type JobProgressEvent,
  type JobSummary,
} from "$lib/types/ipc";
import {
  emitMockTauriEvent,
  mockInvoke,
  mockIsTauri,
} from "../../tauri-mocks";

async function flushAsyncWork(): Promise<void> {
  await new Promise((resolve) => {
    setTimeout(resolve, 0);
  });
}

describe("jobsStore", () => {
  let store: ReturnType<typeof createJobsStore>;

  beforeEach(() => {
    store = createJobsStore();
  });

  it("subscribes to job://progress, hydrates via list_jobs, and reacts to live updates", async () => {
    mockIsTauri.mockReturnValue(true);
    const existing: JobSummary[] = [
      {
        job_id: "job-1",
        kind: "compress",
        status: "running",
        progress: 0.25,
        message_key: "common_job_status_running",
        item_index: 1,
        item_total: 4,
      },
    ];
    mockInvoke.mockResolvedValueOnce(existing);

    const unsubscribe = store.subscribe();
    expect(store.listening).toBe(true);
    await flushAsyncWork();

    expect(mockInvoke).toHaveBeenCalledWith("list_jobs");
    expect(store.allJobs).toHaveLength(1);
    expect(store.hasActiveJobs).toBe(true);
    expect(store.getJob("job-1")?.progress).toBe(0.25);

    const update: JobProgressEvent = {
      job_id: "job-1",
      kind: "compress",
      status: "completed",
      progress: 1,
      message_key: "common_job_status_completed",
      item_index: 4,
      item_total: 4,
      result: { saved_bytes: 12345 },
      error_code: null,
    };
    emitMockTauriEvent(JOB_PROGRESS_EVENT, update);

    expect(store.getJob("job-1")).toEqual(update);
    expect(store.activeJobs).toHaveLength(0);
    expect(store.hasActiveJobs).toBe(false);

    unsubscribe();
    expect(store.listening).toBe(false);

    // Events emitted after unsubscribe are ignored
    emitMockTauriEvent(JOB_PROGRESS_EVENT, {
      ...update,
      job_id: "job-ignored",
    });
    expect(store.getJob("job-ignored")).toBeUndefined();
  });

  it("enqueues a job optimistically and cancels it via IPC", async () => {
    mockIsTauri.mockReturnValue(true);
    mockInvoke.mockResolvedValueOnce({ job_id: "job-99" });

    const handle = await store.enqueue("convert", {
      inputs: ["C:\\a.png", "C:\\b.png"],
    });

    expect(handle).toEqual({ job_id: "job-99" });
    expect(store.getJob("job-99")).toMatchObject({
      job_id: "job-99",
      kind: "convert",
      status: "queued",
      progress: 0,
      item_total: 2,
    });
    expect(store.getActiveJobByKind("convert")?.job_id).toBe("job-99");

    mockInvoke.mockResolvedValueOnce(true);
    const cancelled = await store.cancel("job-99");
    expect(cancelled).toBe(true);
    expect(mockInvoke).toHaveBeenCalledWith("cancel_job", { jobId: "job-99" });
  });

  it("tracks per-kind selectors, dismiss, and clearCompleted accurately", () => {
    store.upsertJob({
      job_id: "c-1",
      kind: "compress",
      status: "completed",
      progress: 1,
      message_key: "common_job_status_completed",
      item_index: 1,
      item_total: 1,
    });
    store.upsertJob({
      job_id: "c-2",
      kind: "compress",
      status: "running",
      progress: 0.5,
      message_key: "common_job_status_running",
      item_index: 1,
      item_total: 2,
    });
    store.upsertJob({
      job_id: "u-1",
      kind: "upscale",
      status: "failed",
      progress: 0.3,
      message_key: "common_job_status_failed",
      item_index: 0,
      item_total: 1,
      error_code: "ErrGpuExecution",
    });

    expect(store.getJobsByKind("compress").map((j) => j.job_id)).toEqual([
      "c-1",
      "c-2",
    ]);
    expect(store.getActiveJobByKind("compress")?.job_id).toBe("c-2");
    expect(store.getLatestJobByKind("compress")?.job_id).toBe("c-2");
    expect(store.getActiveJobByKind("upscale")).toBeUndefined();
    expect(store.getLatestJobByKind("upscale")?.job_id).toBe("u-1");

    store.clearCompleted();
    expect(store.allJobs.map((j) => j.job_id)).toEqual(["c-2"]);

    store.dismiss("c-2");
    expect(store.allJobs).toHaveLength(0);
    expect(store.hasActiveJobs).toBe(false);
  });

  it("captures localized error message when enqueue or cancel fails", async () => {
    mockInvoke.mockRejectedValueOnce({
      code: "ErrValidation",
      details: "inputs required",
    });

    await expect(store.enqueue("compress", {})).rejects.toThrow();
    expect(store.error).toBeTruthy();

    mockInvoke.mockRejectedValueOnce({
      code: "ErrValidation",
      details: "job_id must not be empty",
    });
    const cancelled = await store.cancel("");
    expect(cancelled).toBe(false);
    expect(store.error).toBeTruthy();
  });
});
