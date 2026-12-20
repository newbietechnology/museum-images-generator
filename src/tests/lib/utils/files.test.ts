import { describe, expect, it } from "vitest";
import {
  filterSupportedImagePaths,
  formatBytes,
  getBasename,
  getFileExtension,
} from "$lib/utils/files";

describe("files pure helpers", () => {
  it("extracts basenames from Windows and POSIX paths", () => {
    expect(getBasename("C:\\Users\\demo\\Pictures\\photo.png")).toBe(
      "photo.png",
    );
    expect(getBasename("/home/user/images/output/")).toBe("output");
    expect(getBasename("  ")).toBe("");
  });

  it("extracts lowercase extensions and ignores dotfiles or extensionless paths", () => {
    expect(getFileExtension("C:\\Photos\\IMG_001.JPEG")).toBe("jpeg");
    expect(getFileExtension("archive.tar.webp")).toBe("webp");
    expect(getFileExtension(".gitignore")).toBe("");
    expect(getFileExtension("README")).toBe("");
    expect(getFileExtension("folder/file.")).toBe("");
  });

  it("filters supported image extensions, deduplicates, and counts skipped files", () => {
    const result = filterSupportedImagePaths([
      "C:\\img\\a.PNG",
      "C:\\img\\notes.pdf",
      "C:\\img\\b.webp",
      "C:\\img\\a.PNG",
      "C:\\img\\doc.docx",
      "  ",
    ]);

    expect(result).toEqual({
      paths: ["C:\\img\\a.PNG", "C:\\img\\b.webp"],
      skippedCount: 2,
    });
  });

  it("formats byte counts into compact human-readable labels", () => {
    expect(formatBytes(0)).toBe("0 B");
    expect(formatBytes(-50)).toBe("0 B");
    expect(formatBytes(512)).toBe("512 B");
    expect(formatBytes(380 * 1024)).toBe("380 KB");
    expect(formatBytes(4.2 * 1024 * 1024)).toBe("4.2 MB");
  });
});
