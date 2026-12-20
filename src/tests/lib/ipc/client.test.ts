import { describe, expect, it } from "vitest";
import { clearCache, revealInExplorer } from "$lib/ipc/client";
import {
  mockInvoke,
  mockIsTauri,
  mockRevealItemInDir,
} from "../../tauri-mocks";

describe("IPC client — clearCache & revealInExplorer", () => {
  it("invokes the Rust clear_cache command and returns bytes freed", async () => {
    mockInvoke.mockResolvedValueOnce(4096);

    const bytesFreed = await clearCache();

    expect(mockInvoke).toHaveBeenCalledWith("clear_cache");
    expect(bytesFreed).toBe(4096);
  });

  it("reveals a single file path via tauri-plugin-opener when inside Tauri", async () => {
    mockIsTauri.mockReturnValue(true);

    await revealInExplorer("  C:\\Users\\curator\\output_compressed.webp  ");

    expect(mockRevealItemInDir).toHaveBeenCalledTimes(1);
    expect(mockRevealItemInDir).toHaveBeenCalledWith(
      "C:\\Users\\curator\\output_compressed.webp",
    );
  });

  it("reveals multiple file paths via tauri-plugin-opener when inside Tauri", async () => {
    mockIsTauri.mockReturnValue(true);

    await revealInExplorer([
      " C:\\exports\\a.png ",
      "C:\\exports\\b.png",
    ]);

    expect(mockRevealItemInDir).toHaveBeenCalledTimes(1);
    expect(mockRevealItemInDir).toHaveBeenCalledWith([
      "C:\\exports\\a.png",
      "C:\\exports\\b.png",
    ]);
  });

  it("is a safe no-op outside the Tauri runtime for valid paths", async () => {
    mockIsTauri.mockReturnValue(false);

    await revealInExplorer("C:\\exports\\preview.png");

    expect(mockRevealItemInDir).not.toHaveBeenCalled();
  });

  it("rejects empty paths, empty arrays, and paths containing null bytes", async () => {
    mockIsTauri.mockReturnValue(true);

    await expect(revealInExplorer("")).rejects.toThrow("must not be empty");
    await expect(revealInExplorer("   ")).rejects.toThrow("must not be empty");
    await expect(revealInExplorer("C:\\bad\0path.png")).rejects.toThrow(
      "null byte",
    );
    await expect(revealInExplorer([])).rejects.toThrow("At least one path");
    await expect(revealInExplorer(["C:\\ok.png", "  "])).rejects.toThrow(
      "must not be empty",
    );

    expect(mockRevealItemInDir).not.toHaveBeenCalled();
  });
});
