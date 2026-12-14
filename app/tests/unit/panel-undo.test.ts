// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { useEditor } from "../../src/state/store";
import { defaultAdjustment } from "../../src/state/adjust-edit";
import type { AdjustEdit } from "../../src/state/adjust-edit";
import { KEY_JOIN_MS, canRedoPanel, canUndoPanel, hasPanelUndo, recordPanelChange, redoPanelStep, undoPanelStep } from "../../src/state/panel-undo";
import { arrowStep, steppedValue } from "../../src/shortcuts/arrow-steps";
import { brushAxis, brushAxisLocked, cancelBrush, moveBrush } from "../../src/tools/brush";
import { defaultHsv } from "../../src/tools/hue-band";
import type { DocumentState, LayerState, PreviewRequest } from "../../src/engine/types";
import type { EngineClient } from "../../src/engine/client";

const blur = (radius: number): AdjustEdit => ({
  kind: "GaussianBlur", target: "layer", layerId: "A", adjustment: null, params: { filter: "GaussianBlur", radius },
  original: null, preview: true, sampleMode: null, histogram: null,
});
const withRadius = (e: AdjustEdit, radius: number): AdjustEdit => ({ ...e, params: { filter: "GaussianBlur", radius } });
const hue = (hueValue: number): AdjustEdit => {
  const hsv = defaultHsv();
  hsv.adjustments.Master = { hue: hueValue, saturation: 0, lightness: 0 };
  const adjustment = { ...defaultAdjustment("Hue/Saturation"), hsvSettings: hsv };
  return { kind: "Hue/Saturation", target: "layer", layerId: "A", adjustment, params: null, original: null, preview: true, sampleMode: null, histogram: null };
};
const radiusOf = (e: AdjustEdit) => (e.params as { radius: number }).radius;
const hueOf = (e: AdjustEdit) => e.adjustment!.hsvSettings!.adjustments[e.adjustment!.hsvSettings!.range]?.hue ?? 0;

describe("a filter panel's own undo", () => {
  it("steps settings back and on again, one change at a time", () => {
    let e = blur(1);
    let t = 0;
    const change = (r: number) => { e = recordPanelChange(e, withRadius(e, r), { press: null, now: (t += 10_000), target: null }); };
    change(8); change(12);
    expect(canUndoPanel(e)).toBe(true);
    e = undoPanelStep(e)!;
    expect(radiusOf(e)).toBe(8);
    e = undoPanelStep(e)!;
    expect(radiusOf(e)).toBe(1);
    expect(canUndoPanel(e)).toBe(false);
    expect(undoPanelStep(e)).toBeNull();
    e = redoPanelStep(e)!;
    expect(radiusOf(e)).toBe(8);
    expect(canRedoPanel(e)).toBe(true);
  });

  it("a new change after undoing drops what could be redone", () => {
    let e = blur(1);
    e = recordPanelChange(e, withRadius(e, 8), { press: null, now: 0, target: null });
    e = recordPanelChange(e, withRadius(e, 12), { press: null, now: 5000, target: null });
    e = undoPanelStep(e)!;
    e = recordPanelChange(e, withRadius(e, 20), { press: null, now: 10_000, target: null });
    expect(canRedoPanel(e)).toBe(false);
    expect(radiusOf(undoPanelStep(e)!)).toBe(8);
  });

  it("everything changed while one press is held is one step; a change that changes nothing is none", () => {
    let e = blur(1);
    for (const r of [2, 5, 9, 14]) e = recordPanelChange(e, withRadius(e, r), { press: 7, now: 0, target: null });
    e = recordPanelChange(e, withRadius(e, 14), { press: 8, now: 1, target: null });
    expect(e.past).toHaveLength(1);
    expect(radiusOf(undoPanelStep(e)!)).toBe(1);
    e = recordPanelChange(e, withRadius(e, 30), { press: 9, now: 2, target: null });
    expect(e.past).toHaveLength(2);
  });

  it("typing in one field within a moment is one step; another field, or a pause, is another", () => {
    const field = {};
    const other = {};
    let e = blur(1);
    e = recordPanelChange(e, withRadius(e, 1.5), { press: null, now: 0, target: field });
    e = recordPanelChange(e, withRadius(e, 12), { press: null, now: 100, target: field });
    expect(e.past).toHaveLength(1);
    e = recordPanelChange(e, withRadius(e, 13), { press: null, now: 100 + KEY_JOIN_MS + 1, target: field });
    expect(e.past).toHaveLength(2);
    e = recordPanelChange(e, withRadius(e, 14), { press: null, now: 100 + KEY_JOIN_MS + 2, target: other });
    expect(e.past).toHaveLength(3);
  });

  it("Hue/Saturation: choosing the colors isn't a step, and undo brings back the colors it was made in", () => {
    let e = hue(0);
    const hsv0 = e.adjustment!.hsvSettings!;
    // pick Reds: same settings otherwise
    e = recordPanelChange(e, { ...e, adjustment: { ...e.adjustment!, hsvSettings: { ...hsv0, range: "Reds" } } }, { press: null, now: 0, target: null });
    expect(canUndoPanel(e)).toBe(false);
    const picked = e.adjustment!.hsvSettings!;
    e = recordPanelChange(e, { ...e, adjustment: { ...e.adjustment!, hsvSettings: { ...picked, adjustments: { ...picked.adjustments, Reds: { hue: 30, saturation: 0, lightness: 0 } } } } },
      { press: null, now: 5000, target: null });
    expect(e.past).toHaveLength(1);
    expect(hueOf(e)).toBe(30);
    e = undoPanelStep(e)!;
    expect(e.adjustment!.hsvSettings!.range).toBe("Reds");   // the colors it was made in
    expect(hueOf(e)).toBe(0);
    expect(canUndoPanel(e)).toBe(false);
    e = redoPanelStep(e)!;
    expect(hueOf(e)).toBe(30);
  });

  it("Levels and Curves keep the document's undo", () => {
    expect(hasPanelUndo(blur(1))).toBe(true);
    expect(hasPanelUndo(hue(0))).toBe(true);
    expect(hasPanelUndo({ params: null, adjustment: defaultAdjustment("Levels") })).toBe(false);
    expect(hasPanelUndo({ params: null, adjustment: defaultAdjustment("Curves") })).toBe(false);
  });
});

describe("the store's Undo and Redo while a filter panel is open", () => {
  beforeEach(() => { vi.useFakeTimers(); });
  afterEach(() => { vi.clearAllTimers(); vi.useRealTimers(); });

  it("undoes the panel's settings and leaves the document's history alone", () => {
    const layer = { id: "A", name: "A", visible: true, isGroup: false, parentId: null, opacity: 1, blendMode: "Normal",
      transform: { origin: [0, 0], size: [10, 10], rotation: 0, flipX: false, flipY: false, sampling: "High quality" },
      pixelsWidth: 10, pixelsHeight: 10, pixelsRevision: 1, hasPixels: true, hasMask: false, maskWidth: 0, maskHeight: 0,
      maskRevision: 0, maskEnabled: true, maskLinked: true, maskSourceId: null, maskPlacement: null, maskBackground: 255 } as LayerState;
    const doc = { id: "D", documentId: "D", width: 10, height: 10, resolution: 72, activeLayerId: "A", canUndo: true, canRedo: false,
      isModified: false, undoDepth: 1, undoEntryId: null, path: null, guides: [], undrawn: [], selection: null, layers: [layer] } as DocumentState;
    const history: string[] = [];
    const previews: (PreviewRequest | null)[] = [];
    const engine = {
      state: () => doc,
      setPreview: (_id: string, r: PreviewRequest | null) => { previews.push(r); return { structure: true, canvas: false, layers: [] }; },
      undo: () => { history.push("undo"); return { structure: true, canvas: false, layers: [] }; },
      redo: () => { history.push("redo"); return { structure: true, canvas: false, layers: [] }; },
      adjustmentIsIdentity: () => false,
    } as unknown as EngineClient;
    useEditor.setState({ engine, activeId: "D", documents: { D: doc }, order: ["D"], selectedLayerIds: ["A"], maskSelected: false,
      transformEdit: null, adjustEdit: null, error: null, tool: "move", cropRect: null, sheet: null, busy: false, collapsed: {} });
    const s = () => useEditor.getState();
    expect(s().beginAdjust({ kind: "GaussianBlur" })).toBe(true);
    const start = radiusOf(s().adjustEdit!);
    s().updateAdjust({ params: { filter: "GaussianBlur", radius: 8 } });
    vi.advanceTimersByTime(5000);
    s().updateAdjust({ params: { filter: "GaussianBlur", radius: 12 } });
    s().undo();
    expect(radiusOf(s().adjustEdit!)).toBe(8);
    s().undo();
    expect(radiusOf(s().adjustEdit!)).toBe(start);
    s().redo();
    expect(radiusOf(s().adjustEdit!)).toBe(8);
    expect(history).toEqual([]);   // the document's history was never touched
    expect((previews.at(-1) as { preview: string }).preview).toBe("Filter");
    s().cancelAdjust();
  });
});

describe("Up and Down step a numeric field by 1, Shift by 10", () => {
  const field = (attrs: Partial<HTMLInputElement>, value: string) => {
    const input = document.createElement("input");
    input.type = "number";
    Object.assign(input, attrs);
    input.value = value;
    return input;
  };
  it("whole-number fields step by 1 (10 with Shift), within their range", () => {
    expect(steppedValue(field({ min: "0", max: "100" }, "50"), true, false)).toBe(51);
    expect(steppedValue(field({ min: "0", max: "100" }, "50"), false, true)).toBe(40);
    expect(steppedValue(field({ min: "0", max: "100" }, "95"), true, true)).toBe(100);
    expect(steppedValue(field({ min: "0", max: "100" }, "3"), false, true)).toBe(0);
  });
  it("a field counting in tenths steps by 1 over a wide range", () => {
    expect(steppedValue(field({ min: "0.1", max: "250", step: "0.1" }, "1.5"), true, false)).toBe(2.5);
  });
  it("narrow ranges step finer: Gamma by a tenth, Offset by a hundredth", () => {
    expect(arrowStep(0.01, 9.99, 0.01)).toBe(0.1);
    expect(arrowStep(-0.5, 0.5, 0.001)).toBe(0.01);
    expect(steppedValue(field({ min: "0.01", max: "9.99", step: "0.01" }, "1"), true, false)).toBe(1.1);
    expect(steppedValue(field({ min: "0.01", max: "9.99", step: "0.01" }, "1"), true, true)).toBe(2);
    expect(steppedValue(field({ min: "-0.5", max: "0.5", step: "0.001" }, "0"), true, false)).toBe(0.01);
  });
  it("an empty field starts from its minimum", () => {
    expect(steppedValue(field({ min: "5", max: "100" }, ""), true, false)).toBe(6);
  });
});

describe("a Shift brush stroke keeps to its line", () => {
  it("settles the axis after 3 pixels and keeps the pointer on that row or column", () => {
    expect(brushAxis([100, 150], [101, 151])).toBeNull();
    expect(brushAxis([100, 150], [110, 152])).toBe(true);
    expect(brushAxis([100, 150], [101, 170])).toBe(false);
    expect(brushAxisLocked([300, 260], [100, 150], true)).toEqual([300, 150]);
    expect(brushAxisLocked([300, 260], [100, 150], false)).toEqual([100, 260]);
    expect(brushAxisLocked([101, 151], [100, 150], null)).toEqual([100, 150]);
  });

  it("moveBrush with Shift ends on the line, however far off it the pointer is", () => {
    const draft = { document: "D", layer: "A", mask: false, erasing: false, color: [0, 0, 0, 1] as [number, number, number, number],
      points: [[100, 150]] as [number, number][], pressures: [1], anchor: [100, 150] as [number, number], pointer: [100, 150] as [number, number],
      operation: { kind: "Paint" as const } };
    useEditor.setState({ tool: "brush", working: false, brushDraft: draft, brushOptions: { ...useEditor.getState().brushOptions, smoothing: 0 } });
    for (let x = 110; x <= 300; x += 10) moveBrush([x, 152], 1, true);
    moveBrush([300, 260], 1, true);
    const points = useEditor.getState().brushDraft!.points;
    expect(points.every(p => p[1] === 150)).toBe(true);
    expect(points.at(-1)).toEqual([300, 150]);
    moveBrush([310, 200], 1, false);   // letting go of Shift carries on freehand
    expect(useEditor.getState().brushDraft!.points.at(-1)).toEqual([310, 200]);
    cancelBrush();
  });
});

