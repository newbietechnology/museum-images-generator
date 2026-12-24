import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import zlib from "node:zlib";
import { browser, expect, $ } from "@wdio/globals";

interface OutputConfigSnapshot {
  default_output_dir: string | null;
  filename_suffix: string;
  conflict_policy: "auto_rename" | "overwrite" | "skip";
}

interface AppSettingsSnapshot {
  theme: "light" | "dark" | "system";
  locale: "en" | "id";
  font_size: "sm" | "md" | "lg";
  output: OutputConfigSnapshot;
}

interface JobProgressEvent {
  job_id: string;
  kind: string;
  status: "queued" | "running" | "completed" | "failed" | "cancelled";
  progress: number;
  message_key: string;
  item_index: number;
  item_total: number;
  result?: Record<string, unknown> | null;
  error_code?: string | null;
}

interface JobSummary {
  job_id: string;
  kind: string;
  status: "queued" | "running" | "completed" | "failed" | "cancelled";
  progress: number;
  item_index: number;
  item_total: number;
  error_code?: string | null;
}

interface CompressItemResult {
  input_path: string;
  output_path: string;
  format: string;
  original_size_bytes: number;
  compressed_size_bytes: number;
  bytes_saved: number;
  percent_saved: number;
  kept_original: boolean;
  skipped: boolean;
  warnings?: string[];
}

interface CompressBatchResult {
  processed_count: number;
  skipped_count: number;
  total_original_bytes: number;
  total_compressed_bytes: number;
  total_bytes_saved: number;
  total_percent_saved: number;
  items: CompressItemResult[];
}

interface ConvertItemResult {
  input_path: string;
  output_path: string;
  source_format: string;
  target_format: string;
  original_size_bytes: number;
  output_size_bytes: number;
  ico_sizes?: number[] | null;
  skipped: boolean;
  warnings?: string[];
}

interface ConvertBatchResult {
  processed_count: number;
  skipped_count: number;
  total_original_bytes: number;
  total_output_bytes: number;
  items: ConvertItemResult[];
}

interface SaveImagesResult {
  saved_count: number;
  saved_paths: string[];
  destination: string;
  failures: Array<{ source_path: string; error_code: string; message: string }>;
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

interface E2eJobCaptureState {
  eventId: number;
  events: JobProgressEvent[];
}

interface TauriWindow extends Window {
  __TAURI_INTERNALS__: TauriInternals;
  __TAURI_EVENT_PLUGIN_INTERNALS__?: TauriEventInternals;
  __M1_E2E_CAPTURE__?: E2eJobCaptureState | null;
}

interface JobCancelOutcome {
  ok: boolean;
  cancelElapsedMs?: number;
  cancelReturned?: boolean;
  events?: JobProgressEvent[];
  summary?: JobSummary | null;
  error?: string;
}

const FIXTURES_DIR = path.resolve(
  import.meta.dirname,
  "..",
  "..",
  "src-tauri",
  "tests",
  "fixtures",
);

const CRC32_TABLE = (() => {
  const table = new Uint32Array(256);
  for (let n = 0; n < 256; n += 1) {
    let c = n;
    for (let k = 0; k < 8; k += 1) {
      c = (c & 1) !== 0 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    }
    table[n] = c >>> 0;
  }
  return table;
})();

function crc32(data: Buffer): number {
  let c = 0xffffffff;
  for (let i = 0; i < data.length; i += 1) {
    c = CRC32_TABLE[(c ^ data[i]) & 0xff] ^ (c >>> 8);
  }
  return (c ^ 0xffffffff) >>> 0;
}

function makePngChunk(type: string, data: Buffer): Buffer {
  const typeBuf = Buffer.from(type, "ascii");
  const lenBuf = Buffer.alloc(4);
  lenBuf.writeUInt32BE(data.length, 0);
  const crcBuf = Buffer.alloc(4);
  crcBuf.writeUInt32BE(crc32(Buffer.concat([typeBuf, data])), 0);
  return Buffer.concat([lenBuf, typeBuf, data, crcBuf]);
}

/**
 * Generates a valid RGB PNG using store-only zlib (`level: 0`) so its raw file
 * size is large and deterministically shrinks under `oxipng`/palette compression.
 */
function createUncompressedRgbPng(width: number, height: number): Buffer {
  const signature = Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]);

  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width, 0);
  ihdr.writeUInt32BE(height, 4);
  ihdr[8] = 8; // bit depth
  ihdr[9] = 2; // RGB
  ihdr[10] = 0;
  ihdr[11] = 0;
  ihdr[12] = 0;

  const stride = width * 3 + 1;
  const raw = Buffer.alloc(stride * height);
  for (let y = 0; y < height; y += 1) {
    const rowStart = y * stride;
    raw[rowStart] = 0; // filter: None
    const band = Math.floor(y / 32) % 4;
    for (let x = 0; x < width; x += 1) {
      const px = rowStart + 1 + x * 3;
      raw[px] = band === 0 ? 40 : band === 1 ? 180 : (x & 0xf0);
      raw[px + 1] = band === 2 ? 210 : (y & 0xf0);
      raw[px + 2] = band === 3 ? 230 : ((x + y) & 0xe0);
    }
  }

  const idatPayload = zlib.deflateSync(raw, { level: 0 });
  return Buffer.concat([
    signature,
    makePngChunk("IHDR", ihdr),
    makePngChunk("IDAT", idatPayload),
    makePngChunk("IEND", Buffer.alloc(0)),
  ]);
}

function listTmpFilesRecursive(dir: string): string[] {
  if (!fs.existsSync(dir)) {
    return [];
  }
  const found: string[] = [];
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      found.push(...listTmpFilesRecursive(full));
    } else if (entry.name.endsWith(".tmp")) {
      found.push(full);
    }
  }
  return found;
}

async function invokeTauri<T = unknown>(
  cmd: string,
  args?: Record<string, unknown>,
): Promise<T> {
  const res = await browser.execute(
    async (
      command: string,
      commandArgs: Record<string, unknown> | undefined,
    ): Promise<{ ok: boolean; value?: T; error?: string }> => {
      try {
        const win = window as unknown as TauriWindow;
        const value = await win.__TAURI_INTERNALS__.invoke<T>(
          command,
          commandArgs,
        );
        return { ok: true, value };
      } catch (err: unknown) {
        return {
          ok: false,
          error: err instanceof Error ? err.message : String(err),
        };
      }
    },
    cmd,
    args,
  );

  if (!res.ok) {
    throw new Error(`Tauri IPC "${cmd}" failed: ${res.error ?? "unknown"}`);
  }
  return res.value as T;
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

async function navigateToRoute(routePath: "/" | "/compress" | "/convert"): Promise<void> {
  const currentPath = await browser.execute(() => window.location.pathname);
  if (currentPath === routePath) {
    return;
  }

  if (routePath === "/") {
    const homeLinks = await browser.$$('a[href="/"]');
    if ((await homeLinks.length) > 0 && (await homeLinks[0].isDisplayed())) {
      await homeLinks[0].click();
    } else {
      await browser.execute(() => {
        window.location.href = "/";
      });
    }
    await waitForAppReady();
    await browser.waitUntil(
      async () => browser.execute(() => window.location.pathname === "/"),
      { timeout: 10_000, timeoutMsg: "Did not navigate to /" },
    );
    return;
  }

  if (currentPath !== "/") {
    await navigateToRoute("/");
  }

  const cardTitle =
    routePath === "/compress" ? "Compress Image" : "Convert Format";
  const cardHeading = await $(`//h2[normalize-space(.)="${cardTitle}"]`);
  await cardHeading.waitForDisplayed({ timeout: 10_000 });
  await cardHeading.click();

  await waitForAppReady();
  await browser.waitUntil(
    async () =>
      browser.execute(
        (expected: string) => window.location.pathname === expected,
        routePath,
      ),
    {
      timeout: 10_000,
      timeoutMsg: `Did not navigate to ${routePath}`,
    },
  );
}

/**
 * Emits Tauri's native webview drag-drop event (`tauri://drag-drop`) so the
 * live `Dropzone.svelte` listener receives real filesystem paths without
 * blocking WebDriver on a native Win32 file picker modal.
 */
async function dropFilesIntoWorkspace(filePaths: string[]): Promise<void> {
  const dropzone = await $('[role="region"]');
  await dropzone.waitForDisplayed({ timeout: 10_000 });

  // Allow Dropzone's async `listenFileDrop()` subscription to register.
  await browser.pause(250);

  const emitted = await browser.execute(
    async (paths: string[]): Promise<{ ok: boolean; error?: string }> => {
      try {
        const win = window as unknown as TauriWindow;
        await win.__TAURI_INTERNALS__.invoke("plugin:event|emit_to", {
          target: { kind: "Webview", label: "main" },
          event: "tauri://drag-drop",
          payload: {
            paths,
            position: { x: 200, y: 200 },
          },
        });
        return { ok: true };
      } catch (err: unknown) {
        return {
          ok: false,
          error: err instanceof Error ? err.message : String(err),
        };
      }
    },
    filePaths,
  );

  if (!emitted.ok) {
    throw new Error(`Failed to emit tauri://drag-drop: ${emitted.error ?? "unknown"}`);
  }
}

async function startJobProgressCapture(): Promise<void> {
  const result = await browser.execute(
    async (): Promise<{ ok: boolean; error?: string }> => {
      try {
        const win = window as unknown as TauriWindow;
        if (win.__M1_E2E_CAPTURE__) {
          const prevId = win.__M1_E2E_CAPTURE__.eventId;
          win.__TAURI_EVENT_PLUGIN_INTERNALS__?.unregisterListener(
            "job://progress",
            prevId,
          );
          await win.__TAURI_INTERNALS__.invoke("plugin:event|unlisten", {
            event: "job://progress",
            eventId: prevId,
          });
          win.__M1_E2E_CAPTURE__ = null;
        }

        const events: JobProgressEvent[] = [];
        const handler = win.__TAURI_INTERNALS__.transformCallback((ev) => {
          events.push(ev.payload);
        });
        const eventId = await win.__TAURI_INTERNALS__.invoke<number>(
          "plugin:event|listen",
          {
            event: "job://progress",
            target: { kind: "Any" },
            handler,
          },
        );
        win.__M1_E2E_CAPTURE__ = { eventId, events };
        return { ok: true };
      } catch (err: unknown) {
        return {
          ok: false,
          error: err instanceof Error ? err.message : String(err),
        };
      }
    },
  );

  if (!result.ok) {
    throw new Error(
      `Failed to start job://progress capture: ${result.error ?? "unknown"}`,
    );
  }
}

async function stopJobProgressCapture(): Promise<JobProgressEvent[]> {
  return browser.execute(async (): Promise<JobProgressEvent[]> => {
    const win = window as unknown as TauriWindow;
    const capture = win.__M1_E2E_CAPTURE__;
    if (!capture) {
      return [];
    }
    win.__M1_E2E_CAPTURE__ = null;
    try {
      win.__TAURI_EVENT_PLUGIN_INTERNALS__?.unregisterListener(
        "job://progress",
        capture.eventId,
      );
      await win.__TAURI_INTERNALS__.invoke("plugin:event|unlisten", {
        event: "job://progress",
        eventId: capture.eventId,
      });
    } catch {
      // Ignore cleanup errors if listener already closed.
    }
    return capture.events;
  });
}

describe("M1-QA-03 — Desktop /compress & /convert E2E (WebdriverIO + tauri-driver)", () => {
  let originalSettings: AppSettingsSnapshot | null = null;
  let tempRoot = "";
  let inputsDir = "";
  let outputDir = "";
  let savedDir = "";
  let cancelOutputDir = "";

  let compressiblePngPath = "";
  let sampleWebpPath = "";
  let sampleExifJpgPath = "";
  let sampleAlphaPngPath = "";
  let sampleCmykJpgPath = "";

  before(async () => {
    await waitForAppReady();
    originalSettings = await invokeTauri<AppSettingsSnapshot>("get_settings");

    tempRoot = fs.mkdtempSync(path.join(os.tmpdir(), "mig-m1-e2e-"));
    inputsDir = path.join(tempRoot, "inputs");
    outputDir = path.join(tempRoot, "output");
    savedDir = path.join(tempRoot, "saved");
    cancelOutputDir = path.join(tempRoot, "cancel-output");

    fs.mkdirSync(inputsDir, { recursive: true });
    fs.mkdirSync(outputDir, { recursive: true });
    fs.mkdirSync(savedDir, { recursive: true });
    fs.mkdirSync(cancelOutputDir, { recursive: true });

    compressiblePngPath = path.join(inputsDir, "compressible_large.png");
    fs.writeFileSync(compressiblePngPath, createUncompressedRgbPng(256, 256));

    sampleWebpPath = path.join(inputsDir, "sample_webp.webp");
    sampleExifJpgPath = path.join(inputsDir, "sample_exif_gps.jpg");
    sampleAlphaPngPath = path.join(inputsDir, "sample_alpha.png");
    sampleCmykJpgPath = path.join(inputsDir, "sample_cmyk.jpg");

    fs.copyFileSync(path.join(FIXTURES_DIR, "sample_webp.webp"), sampleWebpPath);
    fs.copyFileSync(
      path.join(FIXTURES_DIR, "sample_exif_gps.jpg"),
      sampleExifJpgPath,
    );
    fs.copyFileSync(
      path.join(FIXTURES_DIR, "sample_alpha.png"),
      sampleAlphaPngPath,
    );
    fs.copyFileSync(
      path.join(FIXTURES_DIR, "sample_cmyk.jpg"),
      sampleCmykJpgPath,
    );

    // Seed deterministic English locale + isolated output folder so E2E never touches user files.
    await invokeTauri("update_settings", {
      patch: {
        locale: "en",
        output: {
          default_output_dir: outputDir,
          filename_suffix: "_processed",
          conflict_policy: "auto_rename",
        },
      },
    });
    await browser.reloadSession();
    await waitForAppReady();
    // Ensure desktop `lg:` breakpoint (>= 1024px) so the right options sidebar is visible.
    await browser.setWindowSize(1280, 860);
  });

  after(async () => {
    await stopJobProgressCapture().catch(() => {});

    if (originalSettings) {
      try {
        await waitForAppReady();
        await invokeTauri("update_settings", {
          patch: {
            theme: originalSettings.theme,
            locale: originalSettings.locale,
            font_size: originalSettings.font_size,
            output: originalSettings.output,
          },
        });
      } catch {
        // Best-effort restore of developer's original local settings.
      }
    }

    if (tempRoot && fs.existsSync(tempRoot)) {
      fs.rmSync(tempRoot, { recursive: true, force: true });
    }
  });

  it("runs single-file /compress flow with presets, quality slider, live job://progress, byte/% savings, and save_images", async () => {
    await navigateToRoute("/compress");
    await dropFilesIntoWorkspace([compressiblePngPath]);

    // Configure step: preset controls and quality slider become active.
    const qualitySlider = await $("#compress-quality-slider");
    await qualitySlider.waitForDisplayed({ timeout: 10_000 });
    await expect(qualitySlider).toBeEnabled();

    const losslessBtn = await $(
      '//button[normalize-space(.)="Lossless"]',
    );
    await losslessBtn.waitForClickable({ timeout: 5_000 });
    await losslessBtn.click();
    await expect(qualitySlider).toBeDisabled();

    const maxCompressionBtn = await $(
      '//button[normalize-space(.)="Max Compression"]',
    );
    await maxCompressionBtn.click();
    await expect(qualitySlider).toBeEnabled();

    const qualityReadout = await $('[data-testid="compress-quality-value"]');
    await expect(qualityReadout).toHaveText("60%");

    await startJobProgressCapture();

    const compressBtn = await $(
      '//button[.//span[normalize-space(.)="Compress Image"]]',
    );
    await compressBtn.waitForClickable({ timeout: 5_000 });
    await compressBtn.click();

    // Wait for result step with savings banner & single summary card.
    const savingsBanner = await $('[data-testid="compress-savings-banner"]');
    await savingsBanner.waitForDisplayed({ timeout: 30_000 });

    const singleSummary = await $(
      '[data-testid="compress-single-result-summary"]',
    );
    await singleSummary.waitForDisplayed({ timeout: 10_000 });

    const events = await stopJobProgressCapture();
    const compressEvents = events.filter((ev) => ev.kind === "compress");
    expect(compressEvents.length).toBeGreaterThanOrEqual(2);
    expect(compressEvents.some((ev) => ev.status === "running")).toBe(true);

    const terminal = compressEvents[compressEvents.length - 1];
    expect(terminal.status).toBe("completed");
    expect(terminal.progress).toBe(1);
    expect(terminal.item_total).toBe(1);

    const batchResult = terminal.result as unknown as CompressBatchResult;
    expect(batchResult.processed_count).toBe(1);
    expect(batchResult.items.length).toBe(1);

    const item = batchResult.items[0];
    expect(item.kept_original).toBe(false);
    expect(item.bytes_saved).toBeGreaterThan(0);
    expect(item.percent_saved).toBeGreaterThan(0);
    expect(fs.existsSync(item.output_path)).toBe(true);
    expect(fs.statSync(item.output_path).size).toBe(item.compressed_size_bytes);

    const ringText = await $('[data-testid="compress-savings-ring"]').getText();
    expect(ringText).toContain("%");

    const saveBtn = await $('//button[.//span[normalize-space(.)="Save Image"]]');
    await saveBtn.waitForDisplayed({ timeout: 5_000 });
    await expect(saveBtn).toBeEnabled();

    // Validate real save_images IPC (single_file) without blocking on native OS Save modal.
    const savedSinglePath = path.join(savedDir, "compressed-single.png");
    const saveResult = await invokeTauri<SaveImagesResult>("save_images", {
      target: {
        mode: "single_file",
        source_path: item.output_path,
        destination_path: savedSinglePath,
      },
    });
    expect(saveResult.saved_count).toBe(1);
    expect(saveResult.failures.length).toBe(0);
    expect(fs.existsSync(savedSinglePath)).toBe(true);

    const savedBytes = fs.readFileSync(savedSinglePath);
    expect(savedBytes.length).toBe(item.compressed_size_bytes);
    expect(savedBytes.subarray(0, 4).equals(Buffer.from([0x89, 0x50, 0x4e, 0x47]))).toBe(
      true,
    );
  });

  it("runs multi-file /compress batch with kept_original, EXIF stripping, and directory save_images", async () => {
    // Verify source EXIF fixture actually contains Exif APP1 bytes before compression.
    const sourceExifBytes = fs.readFileSync(sampleExifJpgPath);
    expect(sourceExifBytes.includes(Buffer.from("Exif\0\0", "ascii"))).toBe(true);

    const processAnotherBtn = await $(
      '//button[.//span[normalize-space(.)="Process Another"]]',
    );
    await processAnotherBtn.waitForClickable({ timeout: 5_000 });
    await processAnotherBtn.click();

    await dropFilesIntoWorkspace([
      compressiblePngPath,
      sampleWebpPath,
      sampleExifJpgPath,
    ]);

    // Ensure Strip EXIF Metadata is checked.
    const stripExifCheckbox = await $(
      '//label[contains(normalize-space(.), "Strip EXIF Metadata")]//input[@type="checkbox"]',
    );
    await stripExifCheckbox.waitForDisplayed({ timeout: 10_000 });
    if (!(await stripExifCheckbox.isSelected())) {
      await stripExifCheckbox.click();
    }

    await startJobProgressCapture();

    const compressBatchBtn = await $(
      '//button[.//span[normalize-space(.)="Compress Images"]]',
    );
    await compressBatchBtn.waitForClickable({ timeout: 5_000 });
    await compressBatchBtn.click();

    const savingsBanner = await $('[data-testid="compress-savings-banner"]');
    await savingsBanner.waitForDisplayed({ timeout: 30_000 });

    const events = await stopJobProgressCapture();
    const compressEvents = events.filter((ev) => ev.kind === "compress");
    const terminal = compressEvents[compressEvents.length - 1];
    expect(terminal.status).toBe("completed");
    expect(terminal.item_total).toBe(3);

    const batchResult = terminal.result as unknown as CompressBatchResult;
    expect(batchResult.processed_count).toBe(3);
    expect(batchResult.items.length).toBe(3);

    const webpResult = batchResult.items.find((entry) =>
      entry.input_path.endsWith("sample_webp.webp"),
    );
    expect(webpResult).toBeDefined();
    expect(webpResult?.kept_original).toBe(true);

    const bannerText = await savingsBanner.getText();
    expect(bannerText.toLowerCase()).toContain("kept original");

    const exifResult = batchResult.items.find((entry) =>
      entry.input_path.endsWith("sample_exif_gps.jpg"),
    );
    expect(exifResult).toBeDefined();
    const compressedExifBytes = fs.readFileSync(exifResult!.output_path);
    expect(
      compressedExifBytes.includes(Buffer.from("Exif\0\0", "ascii")),
    ).toBe(false);

    // Validate batch save_images IPC (directory mode).
    const compressBatchSaveDir = path.join(savedDir, "compress-batch");
    fs.mkdirSync(compressBatchSaveDir, { recursive: true });
    const saveResult = await invokeTauri<SaveImagesResult>("save_images", {
      target: {
        mode: "directory",
        source_paths: batchResult.items.map((entry) => entry.output_path),
        destination_dir: compressBatchSaveDir,
      },
    });

    expect(saveResult.saved_count).toBe(3);
    expect(saveResult.failures.length).toBe(0);
    for (const savedPath of saveResult.saved_paths) {
      expect(fs.existsSync(savedPath)).toBe(true);
      expect(fs.statSync(savedPath).size).toBeGreaterThan(0);
    }
  });

  it("runs single-file /convert flow to multi-size .ico with ICONDIR header and save_images validation", async () => {
    await navigateToRoute("/");
    await navigateToRoute("/convert");
    await dropFilesIntoWorkspace([sampleAlphaPngPath]);

    const formatTrigger = await $('button[aria-label="Target Format"]');
    await formatTrigger.waitForClickable({ timeout: 10_000 });
    await formatTrigger.click();

    const icoOption = await $(
      '//*[@role="option" and normalize-space(.)="ICO"]',
    );
    await icoOption.waitForClickable({ timeout: 5_000 });
    await icoOption.click();

    const icoGroup = await $('[data-testid="convert-ico-sizes-group"]');
    await icoGroup.waitForDisplayed({ timeout: 5_000 });

    // Toggle 64×64 to verify interactive .ico size selection.
    const size64Checkbox = await $(
      '//*[@data-testid="convert-ico-sizes-group"]//label[contains(normalize-space(.), "64")]//input[@type="checkbox"]',
    );
    const was64Selected = await size64Checkbox.isSelected();
    await size64Checkbox.click();
    await browser.waitUntil(
      async () => (await size64Checkbox.isSelected()) !== was64Selected,
      { timeout: 3_000, timeoutMsg: "64×64 .ico checkbox did not toggle" },
    );

    const selectedIcoSizes = await browser.execute((): number[] => {
      const group = document.querySelector(
        '[data-testid="convert-ico-sizes-group"]',
      );
      if (!group) return [];
      const sizes: number[] = [];
      for (const label of Array.from(group.querySelectorAll("label"))) {
        const input = label.querySelector<HTMLInputElement>(
          'input[type="checkbox"]',
        );
        if (input?.checked) {
          const match = (label.textContent ?? "").match(/(\d+)/);
          if (match) {
            sizes.push(Number.parseInt(match[1], 10));
          }
        }
      }
      return sizes.sort((a, b) => a - b);
    });
    expect(selectedIcoSizes.length).toBeGreaterThanOrEqual(2);

    await startJobProgressCapture();

    const convertBtn = await $(
      '//button[.//span[normalize-space(.)="Convert Image"]]',
    );
    await convertBtn.waitForClickable({ timeout: 5_000 });
    await convertBtn.click();

    const singleResult = await $('[data-testid="convert-single-result"]');
    await singleResult.waitForDisplayed({ timeout: 30_000 });

    const formatBadge = await $('[data-testid="convert-result-format-badge"]');
    await expect(formatBadge).toHaveText(/PNG\s*→\s*ICO/i);

    const icoSizesBadge = await $('[data-testid="convert-result-ico-sizes"]');
    await icoSizesBadge.waitForDisplayed({ timeout: 5_000 });
    const icoBadgeText = await icoSizesBadge.getText();
    expect(icoBadgeText).toContain(selectedIcoSizes.join(", "));

    const events = await stopJobProgressCapture();
    const convertEvents = events.filter((ev) => ev.kind === "convert");
    const terminal = convertEvents[convertEvents.length - 1];
    expect(terminal.status).toBe("completed");

    const batchResult = terminal.result as unknown as ConvertBatchResult;
    expect(batchResult.processed_count).toBe(1);
    const item = batchResult.items[0];
    expect(item.target_format).toBe("ico");
    expect(fs.existsSync(item.output_path)).toBe(true);

    // Validate Windows ICONDIR binary header: reserved=0, type=1 (ICO), count=selectedIcoSizes.length.
    const icoBytes = fs.readFileSync(item.output_path);
    expect(icoBytes.length).toBeGreaterThan(22);
    expect(icoBytes.readUInt16LE(0)).toBe(0);
    expect(icoBytes.readUInt16LE(2)).toBe(1);
    expect(icoBytes.readUInt16LE(4)).toBe(selectedIcoSizes.length);

    const savedIcoPath = path.join(savedDir, "converted-multi.ico");
    const saveResult = await invokeTauri<SaveImagesResult>("save_images", {
      target: {
        mode: "single_file",
        source_path: item.output_path,
        destination_path: savedIcoPath,
      },
    });
    expect(saveResult.saved_count).toBe(1);
    expect(saveResult.failures.length).toBe(0);
    expect(fs.readFileSync(savedIcoPath).equals(icoBytes)).toBe(true);
  });

  it("runs multi-file /convert flow to JPEG with quality slider, alpha flattening, and directory save_images", async () => {
    const processAnotherBtn = await $(
      '//button[contains(normalize-space(.), "Process Another")]',
    );
    await processAnotherBtn.waitForClickable({ timeout: 5_000 });
    await processAnotherBtn.click();

    await dropFilesIntoWorkspace([sampleAlphaPngPath, sampleCmykJpgPath]);

    const formatTrigger = await $('button[aria-label="Target Format"]');
    await formatTrigger.waitForClickable({ timeout: 10_000 });
    await formatTrigger.click();

    const jpegOption = await $(
      '//*[@role="option" and normalize-space(.)="JPEG"]',
    );
    await jpegOption.waitForClickable({ timeout: 5_000 });
    await jpegOption.click();

    const qualitySlider = await $("#convert-quality-slider");
    await qualitySlider.waitForDisplayed({ timeout: 5_000 });
    await expect(qualitySlider).toBeEnabled();

    await startJobProgressCapture();

    const convertBatchBtn = await $(
      '//button[.//span[normalize-space(.)="Convert Images"]]',
    );
    await convertBatchBtn.waitForClickable({ timeout: 5_000 });
    await convertBatchBtn.click();

    // Wait for Save Images button in ToolResultStep actions bar.
    const saveBatchBtn = await $(
      '//button[contains(normalize-space(.), "Save Images")]',
    );
    await saveBatchBtn.waitForDisplayed({ timeout: 30_000 });
    await expect(saveBatchBtn).toBeEnabled();

    const events = await stopJobProgressCapture();
    const convertEvents = events.filter((ev) => ev.kind === "convert");
    const terminal = convertEvents[convertEvents.length - 1];
    expect(terminal.status).toBe("completed");
    expect(terminal.item_total).toBe(2);

    const batchResult = terminal.result as unknown as ConvertBatchResult;
    expect(batchResult.processed_count).toBe(2);
    expect(batchResult.items.length).toBe(2);

    for (const item of batchResult.items) {
      expect(item.target_format).toBe("jpeg");
      expect(fs.existsSync(item.output_path)).toBe(true);
      const jpegBytes = fs.readFileSync(item.output_path);
      // JPEG SOI + marker prefix: FF D8 FF
      expect(jpegBytes.subarray(0, 3).equals(Buffer.from([0xff, 0xd8, 0xff]))).toBe(
        true,
      );
    }

    const convertBatchSaveDir = path.join(savedDir, "convert-batch");
    fs.mkdirSync(convertBatchSaveDir, { recursive: true });
    const saveResult = await invokeTauri<SaveImagesResult>("save_images", {
      target: {
        mode: "directory",
        source_paths: batchResult.items.map((entry) => entry.output_path),
        destination_dir: convertBatchSaveDir,
      },
    });

    expect(saveResult.saved_count).toBe(2);
    expect(saveResult.failures.length).toBe(0);
    for (const savedPath of saveResult.saved_paths) {
      expect(fs.existsSync(savedPath)).toBe(true);
    }
  });

  it("cancels a real mid-batch compress job within <= 1s with ErrCancelled and zero leftover .tmp files", async () => {
    const cancelBatchDir = path.join(inputsDir, "cancel-batch");
    fs.mkdirSync(cancelBatchDir, { recursive: true });

    const heavyPng = createUncompressedRgbPng(512, 512);
    const cancelInputs: string[] = [];
    for (let i = 0; i < 32; i += 1) {
      const p = path.join(
        cancelBatchDir,
        `cancel_${String(i).padStart(2, "0")}.png`,
      );
      fs.writeFileSync(p, heavyPng);
      cancelInputs.push(p);
    }

    const outcome = await browser.execute(
      async (
        inputs: string[],
        targetOutputDir: string,
      ): Promise<JobCancelOutcome> => {
        const win = window as unknown as TauriWindow;
        const events: JobProgressEvent[] = [];
        let targetJobId: string | null = null;
        let eventId: number | null = null;
        let cancelRequested = false;
        let cancelStartedAt = 0;
        let cancelPromise: Promise<boolean> | null = null;
        let sawRunning = false;

        return new Promise<JobCancelOutcome>((resolve) => {
          let finished = false;
          const finish = (payload: JobCancelOutcome) => {
            if (finished) return;
            finished = true;
            if (eventId !== null) {
              win.__TAURI_EVENT_PLUGIN_INTERNALS__?.unregisterListener(
                "job://progress",
                eventId,
              );
              void win.__TAURI_INTERNALS__.invoke("plugin:event|unlisten", {
                event: "job://progress",
                eventId,
              });
            }
            resolve(payload);
          };

          const triggerCancel = () => {
            if (!targetJobId || cancelRequested) {
              return;
            }
            cancelRequested = true;
            cancelStartedAt = performance.now();
            cancelPromise = win.__TAURI_INTERNALS__.invoke<boolean>(
              "cancel_job",
              { jobId: targetJobId },
            );
          };

          const timer = setTimeout(() => {
            finish({
              ok: false,
              error: "Timed out waiting for mid-batch compress cancellation",
            });
          }, 30_000);

          const handler = win.__TAURI_INTERNALS__.transformCallback((ev) => {
            const payload = ev.payload;
            if (targetJobId && payload.job_id !== targetJobId) {
              return;
            }
            events.push(payload);

            if (payload.status === "running") {
              sawRunning = true;
              triggerCancel();
            }

            if (
              targetJobId &&
              (payload.status === "cancelled" ||
                payload.status === "completed" ||
                payload.status === "failed")
            ) {
              clearTimeout(timer);
              const cancelElapsedMs =
                cancelStartedAt > 0 ? performance.now() - cancelStartedAt : -1;
              const resolvedCancel = cancelPromise ?? Promise.resolve(false);
              void Promise.all([
                resolvedCancel,
                win.__TAURI_INTERNALS__.invoke<JobSummary[]>("list_jobs"),
              ])
                .then(([cancelReturned, jobs]) => {
                  const summary =
                    jobs.find((job) => job.job_id === targetJobId) ?? null;
                  finish({
                    ok: true,
                    cancelElapsedMs,
                    cancelReturned,
                    events,
                    summary,
                  });
                })
                .catch((err: unknown) =>
                  finish({
                    ok: false,
                    error: err instanceof Error ? err.message : String(err),
                  }),
                );
            }
          });

          void win.__TAURI_INTERNALS__
            .invoke<number>("plugin:event|listen", {
              event: "job://progress",
              target: { kind: "Any" },
              handler,
            })
            .then((id) => {
              eventId = id;
              return win.__TAURI_INTERNALS__.invoke<{ job_id: string }>(
                "enqueue_job",
                {
                  kind: "compress",
                  payload: {
                    inputs,
                    output_dir: targetOutputDir,
                    options: {
                      preset: "max_compression",
                      quality: 60,
                      lossless: false,
                      strip_metadata: true,
                      keep_original_if_smaller: true,
                    },
                  },
                },
              );
            })
            .then((handle) => {
              targetJobId = handle.job_id;
              if (sawRunning) {
                triggerCancel();
              }
            })
            .catch((err: unknown) => {
              clearTimeout(timer);
              finish({
                ok: false,
                error: err instanceof Error ? err.message : String(err),
              });
            });
        });
      },
      cancelInputs,
      cancelOutputDir,
    );

    expect(outcome.ok).toBe(true);
    expect(outcome.cancelReturned).toBe(true);
    expect(outcome.cancelElapsedMs).toBeGreaterThanOrEqual(0);
    expect(outcome.cancelElapsedMs).toBeLessThanOrEqual(1000);

    const events = outcome.events ?? [];
    const last = events[events.length - 1];
    expect(last.status).toBe("cancelled");
    expect(last.error_code).toBe("ErrCancelled");
    expect(outcome.summary?.status).toBe("cancelled");
    expect(outcome.summary?.error_code).toBe("ErrCancelled");

    // Zero leftover `.tmp` files in the output directory.
    expect(listTmpFilesRecursive(cancelOutputDir)).toEqual([]);
  });
});
