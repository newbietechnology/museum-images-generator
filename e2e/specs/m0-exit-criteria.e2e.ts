import { browser, expect, $ } from "@wdio/globals";

interface AppSettingsSnapshot {
  theme: "light" | "dark" | "system";
  locale: "en" | "id";
  font_size: "sm" | "md" | "lg";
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
}

interface JobCompletionOutcome {
  ok: boolean;
  jobId?: string;
  events?: JobProgressEvent[];
  summary?: JobSummary | null;
  error?: string;
}

interface JobCancelOutcome {
  ok: boolean;
  cancelElapsedMs?: number;
  cancelReturned?: boolean;
  events?: JobProgressEvent[];
  summary?: JobSummary | null;
  error?: string;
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

async function openSettingsPage(): Promise<void> {
  const settingsLink = await $('a[href="/settings"]');
  await settingsLink.waitForDisplayed({ timeout: 10_000 });
  await settingsLink.click();

  await browser.waitUntil(
    async () =>
      browser.execute(() => window.location.pathname === "/settings"),
    {
      timeout: 10_000,
      timeoutMsg: "Did not navigate to /settings",
    },
  );
}

describe("M0 Exit Criteria — Real FE↔BE Integration (WebdriverIO + tauri-driver)", () => {
  let originalSettings: AppSettingsSnapshot | null = null;

  before(async () => {
    await waitForAppReady();
    originalSettings = await invokeTauri<AppSettingsSnapshot>("get_settings");
  });

  after(async () => {
    if (!originalSettings) {
      return;
    }
    try {
      await waitForAppReady();
      await invokeTauri("update_settings", {
        patch: {
          theme: originalSettings.theme,
          locale: originalSettings.locale,
          font_size: originalSettings.font_size,
        },
      });
    } catch {
      // Best-effort restore of developer's original local settings.
    }
  });

  it("Criterion 2: switches Theme (Light/Dark/System), Language (en/id), and FontSize (sm/md/lg) instantaneously and persists across full app restart", async () => {
    // Seed a deterministic English + Light + Medium font-size starting state via real Rust ConfigStore.
    await invokeTauri("update_settings", {
      patch: { theme: "light", locale: "en", font_size: "md" },
    });
    await browser.reloadSession();
    await waitForAppReady();
    await openSettingsPage();

    const darkRadio = await $(
      '//*[@role="radio" and contains(normalize-space(.), "Dark")]',
    );
    const lightRadio = await $(
      '//*[@role="radio" and contains(normalize-space(.), "Light")]',
    );
    const systemRadio = await $(
      '//*[@role="radio" and contains(normalize-space(.), "System")]',
    );

    // 1. Instant theme switching: Light -> Dark -> Light -> System -> Dark.
    await darkRadio.waitForClickable({ timeout: 10_000 });
    await darkRadio.click();
    await browser.waitUntil(
      async () =>
        browser.execute(
          () =>
            document.documentElement.classList.contains("dark") &&
            document.documentElement.style.colorScheme === "dark",
        ),
      { timeout: 5_000, timeoutMsg: "Dark theme did not apply to <html>" },
    );

    await lightRadio.click();
    await browser.waitUntil(
      async () =>
        browser.execute(
          () =>
            !document.documentElement.classList.contains("dark") &&
            document.documentElement.style.colorScheme === "light",
        ),
      { timeout: 5_000, timeoutMsg: "Light theme did not apply to <html>" },
    );

    await systemRadio.click();
    await expect(systemRadio).toHaveAttribute("aria-checked", "true");

    // Set final theme to Dark before switching language and restarting.
    await darkRadio.click();
    await expect(darkRadio).toHaveAttribute("aria-checked", "true");

    // 2. Switch language from en -> id through the Settings LanguageSwitcher UI.
    const languageCombobox = await $("#settings-language-select");
    await languageCombobox.waitForClickable({ timeout: 10_000 });
    await languageCombobox.click();

    const idOption = await $(
      '//*[@role="option" and contains(normalize-space(.), "Bahasa Indonesia")]',
    );
    await idOption.waitForClickable({ timeout: 5_000 });
    await idOption.click();

    await browser.waitUntil(
      async () =>
        browser.execute(() => document.documentElement.lang === "id"),
      { timeout: 5_000, timeoutMsg: "Locale did not switch to id on <html>" },
    );

    // 3. Switch font size from md -> lg ("Besar" in id) through FontSizeSwitcher UI.
    const fontSizeCombobox = await $("#settings-fontsize-select");
    await fontSizeCombobox.waitForClickable({ timeout: 10_000 });
    await fontSizeCombobox.click();

    const lgOption = await $(
      '//*[@role="option" and contains(normalize-space(.), "Besar")]',
    );
    await lgOption.waitForClickable({ timeout: 5_000 });
    await lgOption.click();

    await browser.waitUntil(
      async () =>
        browser.execute(() => document.documentElement.dataset.fontSize === "lg"),
      {
        timeout: 5_000,
        timeoutMsg: "Font size did not switch to lg on <html data-font-size>",
      },
    );

    // Wait briefly for atomic settings.json write to flush on disk.
    await browser.waitUntil(
      async () => {
        const persisted = await invokeTauri<AppSettingsSnapshot>("get_settings");
        return (
          persisted.theme === "dark" &&
          persisted.locale === "id" &&
          persisted.font_size === "lg"
        );
      },
      { timeout: 5_000, timeoutMsg: "Settings did not persist in Rust ConfigStore" },
    );

    // 4. Full desktop process restart via WebdriverIO reloadSession().
    await browser.reloadSession();
    await waitForAppReady();
    await openSettingsPage();

    await browser.waitUntil(
      async () =>
        browser.execute(
          () =>
            document.documentElement.classList.contains("dark") &&
            document.documentElement.lang === "id" &&
            document.documentElement.dataset.fontSize === "lg",
        ),
      {
        timeout: 10_000,
        timeoutMsg:
          "Persisted dark theme, id locale, and lg font size did not hydrate after restart",
      },
    );

    const gelapRadio = await $(
      '//*[@role="radio" and contains(normalize-space(.), "Gelap")]',
    );
    await gelapRadio.waitForDisplayed({ timeout: 5_000 });
    await expect(gelapRadio).toHaveAttribute("aria-checked", "true");

    const restartedLangSelect = await $("#settings-language-select");
    await expect(restartedLangSelect).toHaveText("Bahasa Indonesia");

    const restartedFontSizeSelect = await $("#settings-fontsize-select");
    await expect(restartedFontSizeSelect).toHaveText("Besar");
  });

  it("Criterion 3: runs a mock background job end-to-end with live job://progress updates to completion", async () => {
    await waitForAppReady();

    const outcome = await browser.execute(async (): Promise<JobCompletionOutcome> => {
      const win = window as unknown as TauriWindow;
      const events: JobProgressEvent[] = [];
      let targetJobId: string | null = null;
      let eventId: number | null = null;

      return new Promise<JobCompletionOutcome>((resolve) => {
        let finished = false;
        const finish = (payload: JobCompletionOutcome) => {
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

        const timer = setTimeout(() => {
          finish({ ok: false, error: "Timed out waiting for mock job completion" });
        }, 15_000);

        const handler = win.__TAURI_INTERNALS__.transformCallback((ev) => {
          const payload = ev.payload;
          if (targetJobId && payload.job_id !== targetJobId) {
            return;
          }
          events.push(payload);
          if (
            targetJobId &&
            (payload.status === "completed" ||
              payload.status === "failed" ||
              payload.status === "cancelled")
          ) {
            clearTimeout(timer);
            void win.__TAURI_INTERNALS__
              .invoke<JobSummary[]>("list_jobs")
              .then((jobs) => {
                const summary =
                  jobs.find((job) => job.job_id === targetJobId) ?? null;
                finish({
                  ok: true,
                  jobId: targetJobId ?? undefined,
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
                  inputs: ["a.png", "b.png", "c.png", "d.png"],
                  options: { mock_step_delay_ms: 40 },
                },
              },
            );
          })
          .then((handle) => {
            targetJobId = handle.job_id;
          })
          .catch((err: unknown) => {
            clearTimeout(timer);
            finish({
              ok: false,
              error: err instanceof Error ? err.message : String(err),
            });
          });
      });
    });

    expect(outcome.ok).toBe(true);
    expect(outcome.jobId).toBeTruthy();

    const events: JobProgressEvent[] = outcome.events ?? [];
    expect(events.length).toBeGreaterThanOrEqual(3);
    expect(events.some((e: JobProgressEvent) => e.status === "running")).toBe(true);

    const last = events[events.length - 1];
    expect(last.status).toBe("completed");
    expect(last.progress).toBe(1);
    expect(last.item_index).toBe(4);
    expect(last.item_total).toBe(4);
    expect(last.result?.processed_count).toBe(4);
    expect(outcome.summary?.status).toBe("completed");
  });

  it("Criterion 3: cancels a running mock background job instantaneously over real Tauri IPC", async () => {
    await waitForAppReady();

    const outcome = await browser.execute(async (): Promise<JobCancelOutcome> => {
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
            error: "Timed out waiting for mock job cancellation",
          });
        }, 15_000);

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
                kind: "remove_bg",
                payload: {
                  inputs: Array.from(
                    { length: 24 },
                    (_, idx) => `img-${idx}.png`,
                  ),
                  options: { mock_step_delay_ms: 250 },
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
    });

    expect(outcome.ok).toBe(true);
    expect(outcome.cancelReturned).toBe(true);
    expect(outcome.cancelElapsedMs).toBeGreaterThanOrEqual(0);
    expect(outcome.cancelElapsedMs).toBeLessThan(1000);

    const events: JobProgressEvent[] = outcome.events ?? [];
    const last = events[events.length - 1];
    expect(last.status).toBe("cancelled");
    expect(last.error_code).toBe("ErrCancelled");
    expect(outcome.summary?.status).toBe("cancelled");
    expect(outcome.summary?.error_code).toBe("ErrCancelled");
  });
});
