/**
 * Centralized TypeScript IPC & job progress DTOs mirroring
 * `src-tauri/src/model/job.rs` (`job://progress`).
 */

export const JOB_PROGRESS_EVENT = "job://progress" as const;

export type JobKind =
  | "upscale"
  | "remove_bg"
  | "compress"
  | "convert"
  | "inpaint"
  | "yt_analyze";

export type JobStatus =
  | "queued"
  | "running"
  | "completed"
  | "failed"
  | "cancelled";

export type MessageParam = string | number;

export interface JobHandle {
  job_id: string;
}

export interface JobSummary {
  job_id: string;
  kind: JobKind;
  status: JobStatus;
  /** Normalized progress ratio in `[0.0, 1.0]`. */
  progress: number;
  message_key: string;
  item_index: number;
  item_total: number;
  error_code?: string | null;
}

export interface JobProgressEvent {
  job_id: string;
  kind: JobKind;
  status: JobStatus;
  /** Normalized progress ratio in `[0.0, 1.0]`. */
  progress: number;
  message_key: string;
  message_params?: Record<string, MessageParam>;
  item_index: number;
  item_total: number;
  result?: Record<string, unknown> | null;
  error_code?: string | null;
}

export function isTerminalJobStatus(status: JobStatus): boolean {
  return (
    status === "completed" || status === "failed" || status === "cancelled"
  );
}
