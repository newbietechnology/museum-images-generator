import "@testing-library/jest-dom/vitest";
import { afterEach, vi } from "vitest";
import { resetTauriMocks } from "./tauri-mocks";

vi.mock("@tauri-apps/api/core", async () => {
  const mocks = await import("./tauri-mocks");
  return {
    invoke: mocks.mockInvoke,
    convertFileSrc: mocks.mockConvertFileSrc,
    isTauri: mocks.mockIsTauri,
  };
});

vi.mock("@tauri-apps/api/event", async () => {
  const mocks = await import("./tauri-mocks");
  return {
    listen: mocks.mockListen,
    once: mocks.mockOnce,
    emit: mocks.mockEmit,
  };
});

afterEach(() => {
  resetTauriMocks();
});
