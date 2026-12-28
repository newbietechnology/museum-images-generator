/**
 * Shared TypeScript types for the Erase Object mask editor (`MaskEditorToolbar`, `MaskEditor`).
 */

export type MaskToolMode = "brush" | "eraser";

export interface CursorRingSpec {
  diameterPx: number;
  innerStroke: string;
  innerStrokeWidth: number;
  outerStroke: string;
  outerStrokeWidth: number;
  fill: string;
  dash: readonly number[];
  showCenterDot: boolean;
}
