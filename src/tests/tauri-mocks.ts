import type { InvokeArgs, InvokeOptions } from "@tauri-apps/api/core";
import type {
  Event,
  EventCallback,
  EventName,
  Options,
  UnlistenFn,
} from "@tauri-apps/api/event";
import { vi } from "vitest";

type StoredCallback = EventCallback<unknown>;
type InvokeFn = (
  cmd: string,
  args?: InvokeArgs,
  options?: InvokeOptions,
) => Promise<unknown>;
type ListenFn = <T>(
  event: EventName,
  handler: EventCallback<T>,
  options?: Options,
) => Promise<UnlistenFn>;
type RevealItemInDirFn = (path: string | string[]) => Promise<void>;

const eventListeners = new Map<string, Set<StoredCallback>>();
let nextEventId = 1;

const defaultInvoke: InvokeFn = () => Promise.resolve(undefined);

function defaultConvertFileSrc(filePath: string, protocol = "asset"): string {
  return `${protocol}://localhost/${encodeURIComponent(filePath)}`;
}

function defaultIsTauri(): boolean {
  return false;
}

function registerListener(
  event: EventName,
  handler: StoredCallback,
): UnlistenFn {
  let handlers = eventListeners.get(event);
  if (!handlers) {
    handlers = new Set<StoredCallback>();
    eventListeners.set(event, handlers);
  }
  handlers.add(handler);

  return () => {
    const current = eventListeners.get(event);
    if (!current) {
      return;
    }
    current.delete(handler);
    if (current.size === 0) {
      eventListeners.delete(event);
    }
  };
}

const defaultListen: ListenFn = <T>(
  event: EventName,
  handler: EventCallback<T>,
) => {
  const unlisten = registerListener(event, handler as StoredCallback);
  return Promise.resolve(unlisten);
};

const defaultOnce: ListenFn = <T>(
  event: EventName,
  handler: EventCallback<T>,
) => {
  let unlisten: UnlistenFn = () => {};
  const wrapped: StoredCallback = (payload) => {
    unlisten();
    handler(payload as Event<T>);
  };
  unlisten = registerListener(event, wrapped);
  return Promise.resolve(unlisten);
};

function defaultEmit<T>(event: string, payload?: T): Promise<void> {
  emitMockTauriEvent(event, payload);
  return Promise.resolve();
}

const defaultRevealItemInDir: RevealItemInDirFn = () => Promise.resolve();

export const mockInvoke = vi.fn(defaultInvoke);
export const mockConvertFileSrc = vi.fn(defaultConvertFileSrc);
export const mockIsTauri = vi.fn(defaultIsTauri);
export const mockListen = vi.fn(defaultListen);
export const mockOnce = vi.fn(defaultOnce);
export const mockEmit = vi.fn(defaultEmit);
export const mockRevealItemInDir = vi.fn(defaultRevealItemInDir);

/**
 * Dispatches a synthetic Tauri event (e.g., `job://progress`) to all currently
 * registered mock listeners for `event`.
 */
export function emitMockTauriEvent<T>(event: EventName, payload: T): void {
  const handlers = eventListeners.get(event);
  if (!handlers || handlers.size === 0) {
    return;
  }

  const tauriEvent: Event<T> = {
    event,
    id: nextEventId++,
    payload,
  };

  for (const handler of [...handlers]) {
    handler(tauriEvent);
  }
}

/**
 * Resets all Tauri IPC mock spies, custom implementations, and registered event
 * listeners between tests.
 */
export function resetTauriMocks(): void {
  eventListeners.clear();
  nextEventId = 1;

  mockInvoke.mockReset();
  mockInvoke.mockImplementation(defaultInvoke);

  mockConvertFileSrc.mockReset();
  mockConvertFileSrc.mockImplementation(defaultConvertFileSrc);

  mockIsTauri.mockReset();
  mockIsTauri.mockImplementation(defaultIsTauri);

  mockListen.mockReset();
  mockListen.mockImplementation(defaultListen);

  mockOnce.mockReset();
  mockOnce.mockImplementation(defaultOnce);

  mockEmit.mockReset();
  mockEmit.mockImplementation(defaultEmit);

  mockRevealItemInDir.mockReset();
  mockRevealItemInDir.mockImplementation(defaultRevealItemInDir);
}
