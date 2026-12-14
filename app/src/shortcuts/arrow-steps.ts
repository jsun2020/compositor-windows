/** Up and Down in a numeric field step its value by 1, or by 10 with Shift (Mac 1.9.3), in every panel's
 * fields alike. A field that counts in fractions steps finer where its range is narrow, so a few
 * presses do not cross it: Gamma, an offset. A browser's own spinner steps by the field's `step`
 * (1 or 0.01 or 0.5 ...) and ignores Shift, which is why this stands in for it. */

export function decimalsOf(n: number): number {
  if (!Number.isFinite(n) || Number.isInteger(n)) return 0;
  const text = String(n);
  const dot = text.indexOf(".");
  return dot < 0 ? 0 : text.length - dot - 1;
}

/** What one press adds, before Shift: 1 for a whole-number field; for one that counts in fractions
 * (a `step` below 1), 1 over a range of 10 or more, a tenth over a narrower one, a hundredth over
 * one of 1 or less, never finer than the field's own step. */
export function arrowStep(min: number | null, max: number | null, step: number | null): number {
  if (step === null || !Number.isFinite(step) || step <= 0 || step >= 1) return 1;
  const span = min !== null && max !== null ? max - min : Infinity;
  const base = span >= 10 ? 1 : span > 1 ? 0.1 : 0.01;
  return Math.max(base, step);
}

const finite = (v: string): number | null => { if (v === "") return null; const n = Number(v); return Number.isFinite(n) ? n : null; };

/** The value after an Up (or Down) press in `input`, within its `min`..`max`. */
export function steppedValue(input: HTMLInputElement, up: boolean, shift: boolean): number {
  const min = finite(input.min), max = finite(input.max), step = finite(input.step);
  const delta = arrowStep(min, max, step) * (shift ? 10 : 1);
  const now = Number.isFinite(input.valueAsNumber) ? input.valueAsNumber : (min ?? 0);
  const digits = Math.max(decimalsOf(delta), decimalsOf(step ?? 1));
  let next = Number((now + (up ? delta : -delta)).toFixed(digits));
  if (max !== null) next = Math.min(max, next);
  if (min !== null) next = Math.max(min, next);
  return next;
}

/** Sets `input`'s value the way typing would, so the framework's own change handler sees it. */
function setLikeTyping(input: HTMLInputElement, value: string): void {
  const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")?.set;
  if (setter) setter.call(input, value); else input.value = value;
  input.dispatchEvent(new Event("input", { bubbles: true }));
}

export function onArrowKey(e: KeyboardEvent): void {
  if ((e.key !== "ArrowUp" && e.key !== "ArrowDown") || e.defaultPrevented || e.ctrlKey || e.altKey || e.metaKey || e.isComposing) return;
  const input = e.target;
  if (!(input instanceof HTMLInputElement) || input.type !== "number" || input.disabled || input.readOnly) return;
  e.preventDefault();
  setLikeTyping(input, String(steppedValue(input, e.key === "ArrowUp", e.shiftKey)));
}

export function installArrowSteps(): () => void {
  window.addEventListener("keydown", onArrowKey);
  return () => window.removeEventListener("keydown", onArrowKey);
}
