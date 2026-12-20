import type { UnlistenFn } from "@tauri-apps/api/event";
import {
  cancelJob,
  enqueueJob,
  isTauriRuntime,
  listJobs,
  listenJobProgress,
} from "$lib/ipc";
import {
  isTerminalJobStatus,
  type JobHandle,
  type JobKind,
  type JobPayload,
  type JobProgressEvent,
  type JobSummary,
} from "$lib/types/ipc";

function summaryToProgressEvent(
  summary: JobSummary,
  existing?: JobProgressEvent,
): JobProgressEvent {
  return {
    job_id: summary.job_id,
    kind: summary.kind,
    status: summary.status,
    progress: summary.progress,
    message_key: summary.message_key,
    message_params: existing?.message_params,
    item_index: summary.item_index,
    item_total: summary.item_total,
    result: existing?.result ?? null,
    error_code: summary.error_code ?? null,
  };
}

export function createJobsStore() {
  let jobsById = $state<Record<string, JobProgressEvent>>({});
  let jobOrder = $state<string[]>([]);
  let loading = $state(false);
  let listening = $state(false);
  let error = $state<string | null>(null);

  let activeUnlisten: UnlistenFn | null = null;
  let subscriptionToken = 0;

  const allJobs = $derived<JobProgressEvent[]>(
    jobOrder
      .map((id) => jobsById[id])
      .filter((job): job is JobProgressEvent => job !== undefined),
  );

  const activeJobs = $derived<JobProgressEvent[]>(
    allJobs.filter((job) => !isTerminalJobStatus(job.status)),
  );

  const hasActiveJobs = $derived<boolean>(activeJobs.length > 0);

  function upsertJob(event: JobProgressEvent): void {
    const exists = Object.prototype.hasOwnProperty.call(jobsById, event.job_id);
    if (!exists) {
      jobOrder = [...jobOrder, event.job_id];
    }
    jobsById = {
      ...jobsById,
      [event.job_id]: event,
    };
  }

  async function refresh(): Promise<JobProgressEvent[]> {
    if (!isTauriRuntime()) {
      return allJobs;
    }

    loading = true;
    error = null;
    try {
      const summaries = await listJobs();
      for (const summary of summaries) {
        upsertJob(summaryToProgressEvent(summary, jobsById[summary.job_id]));
      }
      return allJobs;
    } catch (err) {
      error =
        err instanceof Error ? err.message : "Failed to load background jobs";
      return allJobs;
    } finally {
      loading = false;
    }
  }

  function subscribe(): () => void {
    if (listening) {
      return () => {};
    }

    listening = true;
    const token = ++subscriptionToken;
    let disposed = false;

    void listenJobProgress((event) => {
      if (disposed || token !== subscriptionToken) {
        return;
      }
      upsertJob(event);
    }).then((unlisten) => {
      if (disposed || token !== subscriptionToken) {
        unlisten();
        return;
      }
      activeUnlisten = unlisten;
    });

    if (isTauriRuntime()) {
      void refresh();
    }

    return () => {
      if (disposed) {
        return;
      }
      disposed = true;
      if (token === subscriptionToken) {
        subscriptionToken += 1;
        listening = false;
        activeUnlisten?.();
        activeUnlisten = null;
      }
    };
  }

  async function enqueue(
    kind: JobKind,
    payload: JobPayload = {},
  ): Promise<JobHandle> {
    error = null;
    try {
      const handle = await enqueueJob(kind, payload);
      if (!Object.prototype.hasOwnProperty.call(jobsById, handle.job_id)) {
        upsertJob({
          job_id: handle.job_id,
          kind,
          status: "queued",
          progress: 0,
          message_key: "common_job_status_queued",
          item_index: 0,
          item_total: payload.inputs?.length ?? 0,
          result: null,
          error_code: null,
        });
      }
      return handle;
    } catch (err) {
      error =
        err instanceof Error ? err.message : "Failed to enqueue background job";
      throw err;
    }
  }

  async function cancel(jobId: string): Promise<boolean> {
    error = null;
    try {
      return await cancelJob(jobId);
    } catch (err) {
      error =
        err instanceof Error ? err.message : "Failed to cancel background job";
      return false;
    }
  }

  function getJob(jobId: string): JobProgressEvent | undefined {
    return jobsById[jobId];
  }

  function getJobsByKind(kind: JobKind): JobProgressEvent[] {
    return allJobs.filter((job) => job.kind === kind);
  }

  function getActiveJobByKind(kind: JobKind): JobProgressEvent | undefined {
    for (let index = allJobs.length - 1; index >= 0; index -= 1) {
      const job = allJobs[index];
      if (job.kind === kind && !isTerminalJobStatus(job.status)) {
        return job;
      }
    }
    return undefined;
  }

  function getLatestJobByKind(kind: JobKind): JobProgressEvent | undefined {
    for (let index = allJobs.length - 1; index >= 0; index -= 1) {
      const job = allJobs[index];
      if (job.kind === kind) {
        return job;
      }
    }
    return undefined;
  }

  function dismiss(jobId: string): void {
    if (!Object.prototype.hasOwnProperty.call(jobsById, jobId)) {
      return;
    }
    const next = { ...jobsById };
    delete next[jobId];
    jobsById = next;
    jobOrder = jobOrder.filter((id) => id !== jobId);
  }

  function clearCompleted(): void {
    const remainingIds = jobOrder.filter((id) => {
      const job = jobsById[id];
      return job !== undefined && !isTerminalJobStatus(job.status);
    });
    const next: Record<string, JobProgressEvent> = {};
    for (const id of remainingIds) {
      next[id] = jobsById[id];
    }
    jobsById = next;
    jobOrder = remainingIds;
  }

  function reset(): void {
    subscriptionToken += 1;
    activeUnlisten?.();
    activeUnlisten = null;
    listening = false;
    loading = false;
    error = null;
    jobsById = {};
    jobOrder = [];
  }

  return {
    get jobs(): Record<string, JobProgressEvent> {
      return jobsById;
    },
    get allJobs(): JobProgressEvent[] {
      return allJobs;
    },
    get activeJobs(): JobProgressEvent[] {
      return activeJobs;
    },
    get hasActiveJobs(): boolean {
      return hasActiveJobs;
    },
    get loading(): boolean {
      return loading;
    },
    get listening(): boolean {
      return listening;
    },
    get error(): string | null {
      return error;
    },
    subscribe,
    refresh,
    enqueue,
    cancel,
    upsertJob,
    getJob,
    getJobsByKind,
    getActiveJobByKind,
    getLatestJobByKind,
    dismiss,
    clearCompleted,
    reset,
  };
}

export const jobsStore = createJobsStore();
