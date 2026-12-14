import type { AdjustEdit, PanelSnapshot } from "./adjust-edit";
import { sameShape } from "./adjust-edit";
import { defaultHsv } from "../tools/hue-band";

/** A filter's or Hue/Saturation's panel has its own undo, of its settings, apart from the
 * document's history (Mac 1.9.3): Ctrl+Z / Ctrl+Shift+Z step the settings back and on again, a drag
 * or a typed value at a time. Levels and Curves keep the document's undo, as on the Mac. */
export function hasPanelUndo(edit: Pick<AdjustEdit, "params" | "adjustment">): boolean {
  if (edit.params) return true;
  const kind = edit.adjustment?.kind;
  return !!kind && kind !== "Levels" && kind !== "Curves";
}

export const canUndoPanel = (edit: AdjustEdit | null): boolean => !!edit && hasPanelUndo(edit) && !!edit.past?.length;
export const canRedoPanel = (edit: AdjustEdit | null): boolean => !!edit && hasPanelUndo(edit) && !!edit.future?.length;

export function snapshotOf(edit: Pick<AdjustEdit, "adjustment" | "params">): PanelSnapshot {
  return { adjustment: edit.adjustment, params: edit.params };
}

/** What counts as a change: picking which colors Hue/Saturation's sliders edit changes nothing on its
 * own, so the range is pinned before two snapshots are compared. */
function comparable(s: PanelSnapshot): unknown {
  const a = s.adjustment;
  if (a?.kind === "Hue/Saturation") return { ...s, adjustment: { ...a, hsvSettings: { ...(a.hsvSettings ?? defaultHsv()), range: "Master" } } };
  return s;
}
export const sameSettings = (a: PanelSnapshot, b: PanelSnapshot): boolean => sameShape(comparable(a), comparable(b));

/** Changes made by keys in one field within this long are one step (typing "12" is not two). */
export const KEY_JOIN_MS = 700;

export interface ChangeContext {
  /** The press of the mouse going on, or null with no button held. */
  press: number | null;
  now: number;
  /** The text field being typed in or stepped, if one is; null otherwise. */
  target: unknown;
}

/** `next` is `prev` with a patch applied; this returns `next` with the undo bookkeeping for the change.
 * A change made while the mouse is held joins the one before it in the same press. */
export function recordPanelChange(prev: AdjustEdit, next: AdjustEdit, ctx: ChangeContext): AdjustEdit {
  if (!hasPanelUndo(prev) || sameSettings(snapshotOf(prev), snapshotOf(next))) return next;
  const last = prev.change;
  const joins = ctx.press !== null
    ? last?.press === ctx.press
    : last?.press === null && ctx.target !== null && last.target === ctx.target && ctx.now - last.at < KEY_JOIN_MS;
  const change = { press: ctx.press, at: ctx.now, target: ctx.target };
  if (joins) return { ...next, change };
  return { ...next, past: [...(prev.past ?? []), snapshotOf(prev)], future: [], change };
}

/** The panel with its settings one step back, or null with nothing to undo. */
export function undoPanelStep(edit: AdjustEdit): AdjustEdit | null {
  const past = edit.past ?? [];
  if (!past.length || !hasPanelUndo(edit)) return null;
  return { ...edit, ...past[past.length - 1], past: past.slice(0, -1), future: [...(edit.future ?? []), snapshotOf(edit)], change: null };
}
export function redoPanelStep(edit: AdjustEdit): AdjustEdit | null {
  const future = edit.future ?? [];
  if (!future.length || !hasPanelUndo(edit)) return null;
  return { ...edit, ...future[future.length - 1], future: future.slice(0, -1), past: [...(edit.past ?? []), snapshotOf(edit)], change: null };
}

// Which press of the mouse is going on, if one is: each change made while it is held is part of one
// gesture, so a dragged slider is one step.
let presses = 0;
let held = false;
let watching = false;
export function watchPresses(): void {
  if (watching || typeof window === "undefined") return;
  watching = true;
  window.addEventListener("pointerdown", () => { presses += 1; held = true; }, true);
  const release = () => { held = false; };
  window.addEventListener("pointerup", release, true);
  window.addEventListener("pointercancel", release, true);
  window.addEventListener("blur", release);
}
export const currentPress = (): number | null => (held ? presses : null);

/** The focused field when it is one whose keys make a run of changes (typing, arrow steps). */
export function keyedField(): Element | null {
  const el = typeof document === "undefined" ? null : document.activeElement as (HTMLInputElement | null);
  return el && el.tagName === "INPUT" && ["number", "text", "range"].includes(el.type) ? el : null;
}
