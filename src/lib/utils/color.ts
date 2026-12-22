import type { RgbColor } from "$lib/types/ipc";

export const DEFAULT_ALPHA_FILL_COLOR: RgbColor = {
  r: 255,
  g: 255,
  b: 255,
};

export function rgbToHex(rgb: RgbColor): string {
  const clampByte = (value: number) =>
    Math.min(255, Math.max(0, Math.round(value)));
  const toHex = (value: number) =>
    clampByte(value).toString(16).padStart(2, "0");
  return `#${toHex(rgb.r)}${toHex(rgb.g)}${toHex(rgb.b)}`;
}

export function hexToRgb(hex: string): RgbColor | null {
  const normalized = hex.trim().replace(/^#/, "");
  if (!/^[0-9a-fA-F]{6}$/.test(normalized)) {
    return null;
  }
  return {
    r: Number.parseInt(normalized.slice(0, 2), 16),
    g: Number.parseInt(normalized.slice(2, 4), 16),
    b: Number.parseInt(normalized.slice(4, 6), 16),
  };
}
