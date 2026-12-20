import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { describe, expect, it, vi } from "vitest";
import {
  getCategories,
  getToolDefinitions,
} from "$lib/components/home/tool-catalog";
import * as m from "$lib/paraglide/messages";
import { emitMockTauriEvent, mockInvoke } from "../../../tauri-mocks";

describe("tool-catalog", () => {
  it("defines all six v1.0 tool routes uniquely", () => {
    const toolDefinitions = getToolDefinitions();
    const routes = toolDefinitions.map((tool) => tool.route);
    const titles = toolDefinitions.map((tool) => tool.title);

    expect(toolDefinitions).toHaveLength(6);
    expect(new Set(routes).size).toBe(6);
    expect(new Set(titles).size).toBe(6);
    expect(routes).toEqual([
      "/compress",
      "/remove-bg",
      "/convert",
      "/thumbnail",
      "/enhance",
      "/remove-object",
    ]);
  });

  it("assigns every tool to a declared non-All category", () => {
    const assignableCategories = new Set<string>(
      getCategories().filter((category) => category !== m.home_category_all()),
    );

    for (const tool of getToolDefinitions()) {
      expect(assignableCategories.has(tool.category)).toBe(true);
    }
  });
});

describe("Tauri IPC test harness", () => {
  it("mocks invoke calls and resolves stubbed payloads", async () => {
    mockInvoke.mockResolvedValueOnce(
      "Hello, Museum! You've been greeted from Rust!",
    );

    const result = await invoke<string>("greet", { name: "Museum" });

    expect(result).toBe("Hello, Museum! You've been greeted from Rust!");
    expect(invoke).toHaveBeenCalledWith("greet", { name: "Museum" });
  });

  it("dispatches synthetic job://progress events and stops after unlisten", async () => {
    interface JobProgressPayload {
      jobId: string;
      percent: number;
      status: "running" | "cancelled";
    }

    const received: JobProgressPayload[] = [];
    const onProgress = vi.fn((event: { payload: JobProgressPayload }) => {
      received.push(event.payload);
    });

    const unlisten = await listen<JobProgressPayload>(
      "job://progress",
      onProgress,
    );

    emitMockTauriEvent<JobProgressPayload>("job://progress", {
      jobId: "job-1",
      percent: 50,
      status: "running",
    });

    expect(onProgress).toHaveBeenCalledTimes(1);
    expect(received).toEqual([
      { jobId: "job-1", percent: 50, status: "running" },
    ]);

    unlisten();

    emitMockTauriEvent<JobProgressPayload>("job://progress", {
      jobId: "job-1",
      percent: 100,
      status: "cancelled",
    });

    expect(onProgress).toHaveBeenCalledTimes(1);
  });
});
