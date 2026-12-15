// Neutral sRGB levels for the workspace, outside the document compositing pipeline.
export interface CanvasColors {
  surround: number;
  checker: readonly [number, number];
}
export const darkCanvas: CanvasColors = { surround: 41, checker: [204, 242] };
export const lightCanvas: CanvasColors = { surround: 219, checker: [217, 235] };
export function grayCss(value: number): string {
  return `rgb(${value}, ${value}, ${value})`;
}
