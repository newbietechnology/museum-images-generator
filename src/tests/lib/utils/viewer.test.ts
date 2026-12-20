import { describe, expect, it } from "vitest";
import {
  clampProgressPercent,
  clampSplitPercent,
  clampZoom,
  formatElapsedDuration,
  stepZoom,
} from "$lib/utils/viewer";

describe("viewer and job progress math helpers", () => {
  it("clamps and steps zoom within 25%..400%", () => {
    expect(clampZoom(10)).toBe(25);
    expect(clampZoom(150.4)).toBe(150);
    expect(clampZoom(999)).toBe(400);
    expect(clampZoom(Number.NaN)).toBe(100);

    expect(stepZoom(100, "in")).toBe(125);
    expect(stepZoom(400, "in")).toBe(400);
    expect(stepZoom(100, "out")).toBe(75);
    expect(stepZoom(25, "out")).toBe(25);
  });

  it("clamps split percentages and progress ratios", () => {
    expect(clampSplitPercent(-10)).toBe(0);
    expect(clampSplitPercent(42.5)).toBe(42.5);
    expect(clampSplitPercent(140)).toBe(100);
    expect(clampSplitPercent(Number.NaN)).toBe(50);

    expect(clampProgressPercent(-0.2)).toBe(0);
    expect(clampProgressPercent(0.644)).toBe(64);
    expect(clampProgressPercent(1.5)).toBe(100);
    expect(clampProgressPercent(Number.NaN)).toBe(0);
  });

  it("formats elapsed durations as MM:SS and H:MM:SS", () => {
    expect(formatElapsedDuration(-5)).toBe("00:00");
    expect(formatElapsedDuration(8)).toBe("00:08");
    expect(formatElapsedDuration(65)).toBe("01:05");
    expect(formatElapsedDuration(3665)).toBe("1:01:05");
  });
});
