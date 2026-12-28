import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import zlib from "node:zlib";
import { browser, expect, $, $$ } from "@wdio/globals";

interface HardwareInfoSnapshot {
  os: string;
  cpu: {
    name: string;
    arch: string;
    logicalCores: number;
    simdFeatures: string[];
    compatible: boolean;
  };
  ramMb: number | null;
  vramMb: number | null;
  gpus: Array<{
    name: string;
    vendor: string;
    vramMb: number | null;
    hardwareAccelerated: boolean;
  }>;
  directmlAvailable: boolean;
  recommendedProvider: string;
}

interface ModelInfoSnapshot {
  id: string;
  name: string;
  feature: string;
  format: string;
  license: string;
  status: string;
  is_active_default: boolean;
  installed_path: string | null;
}

interface RuntimePackSnapshot {
  id: string;
  name: string;
  backend_type: string;
  channel: string;
  version: string;
  compatibility: string;
  status: string;
}

interface AppSettingsSnapshot {
  locale: "en" | "id";
  model_storage_dir: string | null;
  runtime_update_channel: "stable" | "beta";
  default_models: Record<string, string>;
}

interface JobProgressEvent {
  job_id: string;
  kind: string;
  status: "queued" | "running" | "completed" | "failed" | "cancelled";
  progress: number;
  result?: Record<string, unknown> | null;
  error_code?: string | null;
}

interface TauriInternals {
  invoke: <T = unknown>(
    cmd: string,
    args?: Record<string, unknown>,
  ) => Promise<T>;
  transformCallback: (
    callback: (event: { payload: JobProgressEvent }) => void,
    once?: boolean,
  ) => number;
}

interface TauriEventInternals {
  unregisterListener: (event: string, eventId: number) => void;
}

interface TauriWindow extends Window {
  __TAURI_INTERNALS__: TauriInternals;
  __TAURI_EVENT_PLUGIN_INTERNALS__?: TauriEventInternals;
  __M2_E2E_CAPTURE__?: { eventId: number; events: JobProgressEvent[] } | null;
}

// --- Minimal ONNX (16x16 ReduceMean) & PNG fixture builders ---

function pushVarint(out: number[], value: number): void {
  let v = value >>> 0;
  while (true) {
    let b = v & 0x7f;
    v >>>= 7;
    if (v !== 0) {
      b |= 0x80;
    }
    out.push(b);
    if (v === 0) break;
  }
}

function pushLenDelimited(out: number[], fieldNumber: number, payload: number[]): void {
  pushVarint(out, (fieldNumber << 3) | 2);
  pushVarint(out, payload.length);
  for (const b of payload) out.push(b);
}

function pushVarintField(out: number[], fieldNumber: number, value: number): void {
  pushVarint(out, fieldNumber << 3);
  pushVarint(out, value);
}

function asciiBytes(str: string): number[] {
  return Array.from(Buffer.from(str, "utf8"));
}

function encodeValueInfo(name: string, dims: number[]): number[] {
  const shape: number[] = [];
  for (const d of dims) {
    const dim: number[] = [];
    pushVarintField(dim, 1, d);
    pushLenDelimited(shape, 1, dim);
  }
  const tensorType: number[] = [];
  pushVarintField(tensorType, 1, 1); // FLOAT
  pushLenDelimited(tensorType, 2, shape);

  const typeProto: number[] = [];
  pushLenDelimited(typeProto, 1, tensorType);

  const valueInfo: number[] = [];
  pushLenDelimited(valueInfo, 1, asciiBytes(name));
  pushLenDelimited(valueInfo, 2, typeProto);
  return valueInfo;
}

function encodeIntAttr(name: string, value: number): number[] {
  const attr: number[] = [];
  pushLenDelimited(attr, 1, asciiBytes(name));
  pushVarintField(attr, 3, value);
  pushVarintField(attr, 20, 2);
  return attr;
}

function encodeIntsAttr(name: string, values: number[]): number[] {
  const attr: number[] = [];
  pushLenDelimited(attr, 1, asciiBytes(name));
  for (const v of values) pushVarintField(attr, 8, v);
  pushVarintField(attr, 20, 7);
  return attr;
}

function buildMinimalSegmentationOnnx(size = 16): Buffer {
  const reduceNode: number[] = [];
  pushLenDelimited(reduceNode, 1, asciiBytes("input_image"));
  pushLenDelimited(reduceNode, 2, asciiBytes("output_image"));
  pushLenDelimited(reduceNode, 4, asciiBytes("ReduceMean"));
  pushLenDelimited(reduceNode, 5, encodeIntsAttr("axes", [1]));
  pushLenDelimited(reduceNode, 5, encodeIntAttr("keepdims", 1));

  const graph: number[] = [];
  pushLenDelimited(graph, 1, reduceNode);
  pushLenDelimited(graph, 2, asciiBytes("m2_e2e_seg"));
  pushLenDelimited(graph, 11, encodeValueInfo("input_image", [1, 3, size, size]));
  pushLenDelimited(graph, 12, encodeValueInfo("output_image", [1, 1, size, size]));

  const opset: number[] = [];
  pushVarintField(opset, 2, 11);

  const model: number[] = [];
  pushVarintField(model, 1, 7);
  pushLenDelimited(model, 7, graph);
  pushLenDelimited(model, 8, opset);
  return Buffer.from(model);
}

function crc32(buf: Buffer): number {
  let crc = 0xffffffff;
  for (let i = 0; i < buf.length; i += 1) {
    crc ^= buf[i];
    for (let k = 0; k < 8; k += 1) {
      crc = (crc >>> 1) ^ (crc & 1 ? 0xedb88320 : 0);
    }
  }
  return (crc ^ 0xffffffff) >>> 0;
}

function pngChunk(type: string, data: Buffer): Buffer {
  const typeBuf = Buffer.from(type, "ascii");
  const lenBuf = Buffer.alloc(4);
  lenBuf.writeUInt32BE(data.length, 0);
  const crcBuf = Buffer.alloc(4);
  crcBuf.writeUInt32BE(crc32(Buffer.concat([typeBuf, data])), 0);
  return Buffer.concat([lenBuf, typeBuf, data, crcBuf]);
}

function writeSubjectPng(filePath: string, width = 64, height = 64): void {
  const stride = width * 3 + 1;
  const raw = Buffer.alloc(stride * height);
  for (let y = 0; y < height; y += 1) {
    const rowStart = y * stride;
    raw[rowStart] = 0;
    for (let x = 0; x < width; x += 1) {
      const isFg =
        x >= width / 4 &&
        x < (width * 3) / 4 &&
        y >= height / 4 &&
        y < (height * 3) / 4;
      const offset = rowStart + 1 + x * 3;
      raw[offset] = isFg ? 250 : 10;
      raw[offset + 1] = isFg ? 250 : 10;
      raw[offset + 2] = isFg ? 250 : 10;
    }
  }
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width, 0);
  ihdr.writeUInt32BE(height, 4);
  ihdr[8] = 8; // bit depth
  ihdr[9] = 2; // RGB
  const signature = Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]);
  const png = Buffer.concat([
    signature,
    pngChunk("IHDR", ihdr),
    pngChunk("IDAT", zlib.deflateSync(raw)),
    pngChunk("IEND", Buffer.alloc(0)),
  ]);
  fs.writeFileSync(filePath, png);
}

async function waitForAppReady(): Promise<void> {
  await browser.waitUntil(
    async () =>
      browser.execute(() => {
        const win = window as unknown as Partial<TauriWindow>;
        return (
          document.readyState === "complete" &&
          typeof win.__TAURI_INTERNALS__?.invoke === "function"
        );
      }),
    {
      timeout: 15_000,
      timeoutMsg: "Tauri WebView2 runtime did not initialize within 15s",
    },
  );
}

async function invokeBackend<T>(
  cmd: string,
  args: Record<string, unknown> = {},
): Promise<T> {
  const res = await browser.execute(
    async (
      command: string,
      payload: Record<string, unknown>,
    ): Promise<{ ok: boolean; value?: T; error?: string }> => {
      try {
        const win = window as unknown as TauriWindow;
        const value = await win.__TAURI_INTERNALS__.invoke<T>(command, payload);
        return { ok: true, value };
      } catch (err: unknown) {
        return {
          ok: false,
          error: err instanceof Error ? err.message : JSON.stringify(err),
        };
      }
    },
    cmd,
    args,
  );
  if (!res.ok) {
    throw new Error(`IPC ${cmd} failed: ${res.error ?? "unknown error"}`);
  }
  return res.value as T;
}

describe("M2-QA-01 — 5-Tab Settings, Runtime/Model Managers & Remove BG E2E", () => {
  let tempDir = "";
  let importedModelId: string | null = null;
  let originalLocale: "en" | "id" = "en";

  before(async () => {
    await waitForAppReady();
    tempDir = fs.mkdtempSync(path.join(os.tmpdir(), "mig-m2-e2e-"));
    const settings = await invokeBackend<AppSettingsSnapshot>("get_settings");
    originalLocale = settings.locale;
    if (originalLocale !== "en") {
      await invokeBackend("update_settings", { patch: { locale: "en" } });
    }
  });

  after(async () => {
    if (importedModelId) {
      try {
        await invokeBackend("delete_model", { modelId: importedModelId });
      } catch {
        // Ignore cleanup errors if model was already removed.
      }
    }
    if (originalLocale !== "en") {
      try {
        await invokeBackend("update_settings", {
          patch: { locale: originalLocale },
        });
      } catch {
        // Ignore restore errors.
      }
    }
    if (tempDir && fs.existsSync(tempDir)) {
      fs.rmSync(tempDir, { recursive: true, force: true });
    }
  });

  it("renders all 5 Settings tabs with live hardware, runtime channels, and canonical model catalog", async () => {
    await browser.execute(() => {
      window.location.hash = "";
      window.history.pushState({}, "", "/settings");
      window.dispatchEvent(new PopStateEvent("popstate"));
    });

    // Navigate via Settings link if SPA router didn't switch on popstate
    const settingsNav = await $('a[href="/settings"]');
    if (await settingsNav.isExisting()) {
      await settingsNav.click();
    }

    const tabList = await $('[role="tablist"]');
    await tabList.waitForDisplayed({ timeout: 10_000 });
    const tabs = await $$('[role="tab"]');
    expect(tabs.length).toBe(5);

    // 1. Hardware tab + live get_hardware_info
    const hardwareInfo = await invokeBackend<HardwareInfoSnapshot>("get_hardware_info");
    expect(hardwareInfo.cpu.name.length).toBeGreaterThan(0);
    expect(hardwareInfo.cpu.logicalCores).toBeGreaterThan(0);
    expect(hardwareInfo.cpu.simdFeatures).toContain("x86_64");

    await tabs[1].click();
    await browser.waitUntil(
      async () => {
        const bodyText = await $("body").getText();
        return bodyText.includes(hardwareInfo.cpu.name);
      },
      { timeout: 10_000, timeoutMsg: "Hardware tab did not render live CPU name" },
    );

    // 2. Runtime tab + Stable/Beta channels
    const stableRuntimes = await invokeBackend<RuntimePackSnapshot[]>(
      "list_runtimes",
      { channel: "stable" },
    );
    const betaRuntimes = await invokeBackend<RuntimePackSnapshot[]>(
      "list_runtimes",
      { channel: "beta" },
    );
    expect(stableRuntimes.length).toBe(4);
    expect(betaRuntimes.length).toBe(4);
    expect(stableRuntimes.every((r) => r.version === "b13718")).toBe(true);
    expect(betaRuntimes.every((r) => r.version === "b13721")).toBe(true);

    await tabs[2].click();
    await browser.waitUntil(
      async () => {
        const bodyText = await $("body").getText();
        return bodyText.includes("CPU llama.cpp (Windows)");
      },
      { timeout: 10_000, timeoutMsg: "Runtime tab did not render CPU llama.cpp card" },
    );

    // 3. Model tab + canonical model_storage_dir + OSI allowlist
    const settings = await invokeBackend<AppSettingsSnapshot>("get_settings");
    expect(typeof settings.model_storage_dir).toBe("string");
    expect((settings.model_storage_dir ?? "").length).toBeGreaterThan(0);

    const models = await invokeBackend<ModelInfoSnapshot[]>("list_models");
    const ids = models.map((m) => m.id);
    expect(ids).toContain("birefnet-lite");
    expect(ids).toContain("isnet-general-use");
    expect(ids.some((id) => id.toLowerCase().includes("rmbg"))).toBe(false);

    await tabs[3].click();
    await browser.waitUntil(
      async () => {
        const bodyText = await $("body").getText();
        return bodyText.includes("BiRefNet-lite");
      },
      { timeout: 10_000, timeoutMsg: "Model tab did not render BiRefNet-lite" },
    );

    // 4. About tab
    await tabs[4].click();
    await browser.pause(200);
  });

  it("imports a local ONNX model, runs Remove BG end-to-end via IPC, and verifies /remove-bg route", async () => {
    const onnxPath = path.join(tempDir, "e2e_seg_model.onnx");
    const inputPngPath = path.join(tempDir, "e2e_subject.png");
    const outputDir = path.join(tempDir, "e2e_out");
    fs.mkdirSync(outputDir, { recursive: true });
    fs.writeFileSync(onnxPath, buildMinimalSegmentationOnnx(16));
    writeSubjectPng(inputPngPath, 64, 64);

    const imported = await invokeBackend<ModelInfoSnapshot>("import_model", {
      feature: "remove_bg",
      sourcePath: onnxPath,
    });
    importedModelId = imported.id;
    expect(imported.status).toBe("installed");
    expect(imported.feature).toBe("remove_bg");

    // Start listening to job://progress and enqueue a real Remove BG job
    await browser.execute(async () => {
      const win = window as unknown as TauriWindow;
      const events: JobProgressEvent[] = [];
      const callbackId = win.__TAURI_INTERNALS__.transformCallback((event) => {
        events.push(event.payload);
      }, false);
      const eventId = await win.__TAURI_INTERNALS__.invoke<number>(
        "plugin:event|listen",
        {
          event: "job://progress",
          target: { kind: "Any" },
          handler: callbackId,
        },
      );
      win.__M2_E2E_CAPTURE__ = { eventId, events };
    });

    const handle = await invokeBackend<{ job_id: string }>("enqueue_job", {
      kind: "remove_bg",
      payload: {
        inputs: [inputPngPath],
        output_dir: outputDir,
        options: {
          model_id: imported.id,
          background: { mode: "transparent" },
          output_format: "png",
          edge_feather_px: 1,
          edge_decontaminate: true,
        },
      },
    });
    expect(handle.job_id.length).toBeGreaterThan(0);

    let terminalEvent: JobProgressEvent | undefined;
    await browser.waitUntil(
      async () => {
        const events = await browser.execute(() => {
          const win = window as unknown as TauriWindow;
          return win.__M2_E2E_CAPTURE__?.events ?? [];
        });
        terminalEvent = events.find(
          (e) =>
            e.job_id === handle.job_id &&
            (e.status === "completed" ||
              e.status === "failed" ||
              e.status === "cancelled"),
        );
        return Boolean(terminalEvent);
      },
      { timeout: 30_000, timeoutMsg: "Remove BG E2E job did not complete" },
    );

    await browser.execute(() => {
      const win = window as unknown as TauriWindow;
      const cap = win.__M2_E2E_CAPTURE__;
      if (cap && win.__TAURI_EVENT_PLUGIN_INTERNALS__) {
        win.__TAURI_EVENT_PLUGIN_INTERNALS__.unregisterListener(
          "job://progress",
          cap.eventId,
        );
      }
      win.__M2_E2E_CAPTURE__ = null;
    });

    expect(terminalEvent?.status).toBe("completed");
    const result = terminalEvent?.result as {
      processed_count: number;
      failed_count: number;
      items: Array<{ output_path: string | null }>;
    };
    expect(result.processed_count).toBe(1);
    expect(result.failed_count).toBe(0);
    const outPath = result.items[0]?.output_path;
    expect(outPath).toBeTruthy();
    expect(fs.existsSync(outPath!)).toBe(true);

    // Navigate to /remove-bg and confirm it renders without ModelRequiredBanner
    await browser.execute(() => {
      window.location.assign("/remove-bg");
    });
    await waitForAppReady();
    await browser.waitUntil(
      async () => browser.execute(() => window.location.pathname === "/remove-bg"),
      { timeout: 10_000, timeoutMsg: "Failed to navigate to /remove-bg" },
    );
    const banner = await $('[data-testid="model-required-banner"]');
    expect(await banner.isExisting()).toBe(false);
  });
});
