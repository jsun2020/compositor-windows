import { colorTuple } from "../tools/color";
import { canPaintNow, useEditor } from "../state/store";
import { activeLayer, visibleIds } from "../state/selection";
import type { AdjustmentKind, BlendMode, SelectionMode } from "../engine/types";
import { isEditableKind } from "../engine/types";
import type { DropTarget } from "../panels/layer-rows";

/** Every blend mode in the order the Mac's menu lists them and Shift+= / Shift+- steps through them
 * (`LayerBlendMode.allCases`, LayerAppearance.swift:4-13): Normal, then the darkening, lightening,
 * contrast, comparative and component groups. */
export const BLEND_MODES: BlendMode[] = ["Normal", "Darken", "Multiply", "Color Burn", "Linear Burn", "Lighten", "Screen", "Color Dodge",
  "Linear Dodge (Add)", "Overlay", "Soft Light", "Hard Light", "Vivid Light", "Linear Light", "Pin Light", "Hard Mix",
  "Difference", "Exclusion", "Subtract", "Divide", "Hue", "Saturation", "Color", "Luminosity"];

function ctx() { const s = useEditor.getState(); const doc = s.activeId ? s.documents[s.activeId] : null; return doc && s.engine ? { s, doc, engine: s.engine, selected: s.selectedLayerIds, active: activeLayer(doc) } : null; }

export function deleteSelected(): void {
  const c = ctx(); if (!c || c.selected.length === 0) return;
  c.s.commitTransform();
  const dependents = c.engine.clipDependents(c.doc.id, c.selected);
  let bake = false;
  if (dependents.length > 0) bake = window.confirm("This layer supplies a clipping mask.\n\nOK bakes the masked look into the dependent layers. Cancel removes the links instead.");
  c.s.run({ type: "DeleteLayers", ids: c.selected, bake });
}
export function duplicateSelected(dx = 0, dy = 0): void {
  const c = ctx();
  if (!c?.active || c.s.working || c.s.panelOwnsDocument()) return;
  c.s.commitTransform();
  const ids = c.selected.length ? c.selected : [c.active.id];
  const originals = new Set(c.doc.layers.map(layer => layer.id));
  if (!c.s.run({type:"DuplicateLayers", ids, dx, dy})) return;
  const state = useEditor.getState(), doc = state.documents[c.doc.id];
  const copies = doc.layers.filter(layer => !originals.has(layer.id));
  const roots = copies.filter(layer => !layer.parentId || originals.has(layer.parentId));
  state.selectLayers(roots.map(layer => layer.id), doc.activeLayerId);
}

/** A clipped layer whose base is hidden does not show, whatever its own eye says. Its eye shows the whole stack again, as
 *  in Photoshop: the base and every layer clipped to it. Null when `id` is not such a layer. */
export function hiddenClippingStack(layers: { id: string; visible: boolean; parentId: string | null; maskSourceId: string | null }[], id: string): string[] | null {
  const layer = layers.find(l => l.id === id), base = layer?.maskSourceId ? layers.find(l => l.id === layer.maskSourceId) : undefined;
  if (!layer || !base || base.parentId !== layer.parentId || base.visible) return null;
  return [base.id, ...layers.filter(l => l.maskSourceId === base.id && l.parentId === base.parentId).map(l => l.id)];
}
export function toggleLayerEye(id: string, visible: boolean): void {
  const s = useEditor.getState(), doc = s.activeId ? s.documents[s.activeId] : null;
  const stack = doc ? hiddenClippingStack(doc.layers, id) : null;
  s.run(stack ? { type: "SetLayersVisible", ids: stack, visible: true } : { type: "SetLayerVisible", id, visible });
}
export function toggleSelectedVisibility(): void {
  const c = ctx();
  if (c?.active) c.s.run({type:"SetLayersVisible", ids:[...new Set([...c.selected,c.active.id])], visible:!c.active.visible});
}

export function canConvertSelectedDepth(depth: "Eight" | "Sixteen"): boolean {
  const c = ctx();
  if (!c?.active || c.s.maskSelected) return false;
  const selected = new Set([...c.selected,c.active.id]);
  const parents = new Map(c.doc.layers.map(l => [l.id,l.parentId]));
  return c.doc.layers.some(layer => {
    if (layer.isGroup || layer.gif || layer.text || layer.adjustment || (layer.pixelDepth ?? "Eight") === depth) return false;
    for (let id: string | null = layer.id; id; id = parents.get(id) ?? null) if (selected.has(id)) return true;
    return false;
  });
}
export function convertSelectedDepth(depth: "Eight" | "Sixteen"): void {
  const c = ctx();
  if (c?.active) c.s.run({type:"ConvertLayersDepth", ids:[...new Set([...c.selected,c.active.id])], depth});
}
export function groupSelected(): void { const c = ctx(); if (!c) return; c.s.commitTransform(); c.s.run({ type: "GroupLayers", ids: c.selected }); }
/** Ungroup Layers needs a folder as the active layer (`canUngroupLayers`, LayerGroups.swift:215 at v1.4.5). */
export function canUngroupActive(): boolean { const c = ctx(); return !!c?.active?.isGroup && !c.s.panelOwnsDocument(); }
/** The active folder's children take its place and the folder goes; the children are selected, the first
 * one active (`ungroupLayers`, LayerGroups.swift:220-239 at v1.4.5), and the folder's collapsed state goes. */
export function ungroupActive(): void {
  const c = ctx(); if (!c || !canUngroupActive()) return;
  const folder = c.active!.id;
  const children = c.doc.layers.filter((l) => l.parentId === folder).map((l) => l.id);
  c.s.commitTransform();
  if (!c.s.run({ type: "UngroupLayers", id: folder })) return;
  const st = useEditor.getState();
  st.selectLayers(children, children[0] ?? null);
  if (st.activeId && (st.collapsed[st.activeId] ?? []).includes(folder)) st.toggleCollapsed(folder);
}
export function mergeSelected(): void { const c = ctx(); if (!c) return; c.s.commitTransform(); if (c.engine.mergeAction(c.doc.id, c.selected)) c.s.run({ type: "MergeLayers", ids: c.selected }); }
export function mergeTitle(): string { const c = ctx(); return (c && c.engine.mergeAction(c.doc.id, c.selected)) || "Merge Down"; }
export function addFolder(): void { const c = ctx(); if (!c) return; c.s.commitTransform(); c.s.run({ type: "AddGroup" }); }
// Adding or deleting a mask is a structural change, so it commits any pending edit first,
// like every other action here. Without that, a pending mask move survives the mask it moves
// and Enter later fails with "the layer has no mask"; macOS disables both menu items while a
// transform is pending (canEditLayers requires transformEdit == nil).
// With a selection, Add Mask reveals it ("Reveal Selection") or, when `revealing` is false, hides it
// ("Hide Selection"), and uses it up, one undo step (LayerMask.swift:237-267 at v1.4.5); every Add
// Mask entry point on the Mac goes through that one `addMask`.
export function addMaskToActive(revealing: boolean): void {
  const c = ctx(); if (!c?.active || c.active.hasMask) return; c.s.commitTransform();
  const ok = c.s.run(c.doc.selection ? { type: "AddMaskFromSelection", id: c.active.id, revealing } : { type: "AddMask", id: c.active.id, revealing });
  if (ok) c.s.setMaskSelected(true);
}
/** Whether Delete may clear through the selection now (`canPaint`, EditorSession+Brush.swift:5-11):
 * one layer targeted, shown, a pixel layer or an enabled mask, a selection with something in it,
 * no crop rectangle pending (`canEditLayers`: `cropRect == nil`) and no job's result to come (the
 * Mac's `canPaint` wants `!isProjectBusy`; final review minor 10). */
export function canClearSelected(): boolean {
  const c = ctx(); if (!c?.active || !c.doc.selection || c.doc.selection.empty || c.selected.length !== 1 || c.s.panelOwnsDocument() || c.s.cropRect || c.s.working) return false;
  if (!visibleIds(c.doc).has(c.active.id)) return false;
  return c.s.maskSelected && c.active.hasMask ? c.active.maskEnabled : !c.active.isGroup && c.active.hasPixels;
}
/** Delete / Backspace (`deleteKeyPressed`, SelectionEdits.swift:60-63): with a selection, clears the
 * selected pixels, or fills the targeted mask white there ("Clear" / "Fill Mask"); an edit that may
 * not paint now does nothing. Without one, deletes the selected layers as before. */
export function deleteKeyPressed(): void {
  const c = ctx(); if (!c) return;
  if (!c.doc.selection) { deleteSelected(); return; }
  if (!canClearSelected()) return;
  // On a mask the selection fills with the mask's background colour, as in Photoshop
  // (`clearSelectedPixels`, SelectionEdits.swift:53-58); white unless the palette was swapped.
  if (c.s.maskTargeted()) { fillActive(true); return; }
  c.s.run({ type: "ClearSelectedPixels", id: c.active!.id, mask: false });
}

/** Whether a fill can paint now: the store's `canPaintNow`, and no crop rectangle pending (the Mac's
 * `canEditLayers` wants `cropRect == nil`). */
export function canPaint(): boolean {
  const s = useEditor.getState();
  return !(s.tool === "crop" && s.cropRect) && canPaintNow();
}

/** Alt+Backspace / Ctrl+Backspace: the selection (or the whole layer) filled with the foreground or
 * background colour, one undo step; on a mask its black or white (`fillSelection`,
 * SelectionEdits.swift:40-50). With the job worker, a fill that paints more than `jobPixels` goes to
 * it, decided by the pixels it paints (`editPixels`, ruling C1), not the size the layer stores; one the
 * engine refuses for its size shows why and sends nothing (the worker, seeing one layer, could not). */
export function fillActive(background: boolean): void {
  // A pending gradient is applied first (fix round 1, I-1): without this a large layer's Fill could
  // paint over it while its own job still ran, and a later Return would silently drop the gradient.
  // `canPaint`, read fresh below, refuses while that job's result is still to come.
  useEditor.getState().commitGradient();
  if (!canPaint()) return;
  const c = ctx()!;
  const mask = c.s.maskTargeted();
  const command = { type: "Fill" as const, id: c.active!.id, mask, color: colorTuple(c.s.paletteColor(background)) };
  if (c.s.jobs) {
    let painted: number;
    try { painted = c.s.engine!.editPixels(c.s.activeId!, c.active!.id, mask); }
    catch (e) { useEditor.setState({ error: String(e instanceof Error ? e.message : e) }); return; }
    if (painted > c.s.jobPixels) { void c.s.runEditJob(command, c.active!.id); return; }
  }
  c.s.run(command);
}
/** Ctrl-click on a thumbnail, or Select > Layer's Pixels / Mask's Black Areas (MaskTracing.swift:73-94). */
export function loadSelection(id: string, mask: boolean, mode: SelectionMode = "Replace"): void {
  const c = ctx(); if (!c) return;
  const antialiased = c.s.selectionOptions.antialiased;
  c.s.run(mask ? { type: "LoadMaskSelection", id, mode, antialiased } : { type: "LoadLayerSelection", id, mode, antialiased });
}
export function deleteMaskOfActive(): void { const c = ctx(); if (!c?.active?.hasMask) return; c.s.commitTransform(); c.s.run({ type: "DeleteMask", id: c.active.id }); c.s.setMaskSelected(false); }
export function toggleMaskEnabled(): void { const c = ctx(); if (!c?.active?.hasMask) return; c.s.run({ type: "SetMaskEnabled", id: c.active.id, enabled: !c.active.maskEnabled }); }
export function toggleMaskLink(): void { const c = ctx(); if (!c?.active?.hasMask) return; c.s.commitTransform(); c.s.run({ type: "SetMaskLinked", id: c.active.id, linked: !c.active.maskLinked }); }
export function invertMaskOfActive(): void { const c = ctx(); if (!c?.active?.hasMask) return; c.s.run({ type: "InvertMask", id: c.active.id }); }
export function fillMaskOfActive(white: boolean): void { const c = ctx(); if (!c?.active?.hasMask) return; c.s.run({ type: "FillMask", id: c.active.id, white }); }
export function blurMaskOfActive(): void {
  const c = ctx(); if (!c?.active?.hasMask) return;
  const text = window.prompt("Blur radius (pixels)", "4"); if (text === null) return;
  const radius = Number(text); if (!Number.isFinite(radius) || radius <= 0) { c.s.setError("Enter a radius greater than 0."); return; }
  c.s.run({ type: "BlurMask", id: c.active.id, radius });
}
// Guarded here rather than at each call site, so the Ctrl+Alt+G shortcut, the Layer menu item
// and the context menu all behave alike. macOS guards inside `toggleClippingMask` the same way
// and returns silently; nothing below to clip to is a no-op, not an error worth a banner.
export function toggleClippingOfActive(): void {
  const c = ctx();
  if (!c?.active || !canClipActive()) return;
  c.s.run({ type: "ToggleLayersClipping", ids: [...new Set([...c.selected, c.active.id])] });
}
export function canClipActive(): boolean {
  const c = ctx();
  if (!c?.active) return false;
  if (c.selected.length <= 1) return c.engine.canToggleClipping(c.doc.id,c.active.id);
  return c.engine.canToggleSelectedClipping(c.doc.id,[...new Set([...c.selected,c.active.id])]);
}
export function clippingTitle(): string {
  const c = ctx();
  const selected = new Set(c?.selected);
  if (c?.active) selected.add(c.active.id);
  return c && selected.size && c.doc.layers.filter(l => selected.has(l.id)).every(l => l.maskSourceId)
    ? "Release Clipping Mask" : "Create Clipping Mask";
}
export function flipSelected(horizontal: boolean): void { const c = ctx(); if (!c) return; c.s.commitTransform(); c.s.run({ type: "FlipLayers", ids: c.selected, horizontal }); }
/** Whether the active layer has a sibling `offset` steps away to swap with. Mirrors macOS's
 * `canMoveActiveLayer(by:)`: siblings are the layers sharing its parent, in array order. */
export function canMoveActiveBy(offset: number): boolean {
  const c = ctx(); if (!c?.active) return false;
  const siblings = c.doc.layers.filter((l) => l.parentId === c.active!.parentId);
  const index = siblings.findIndex((l) => l.id === c.active!.id);
  return index >= 0 && index + offset >= 0 && index + offset < siblings.length;
}
// Already at the top or bottom of its stack is a no-op, not an error: macOS's
// `moveActiveLayer(by:)` guards on the same predicate and returns without opening a
// transaction. The engine op keeps returning Err for a programmatic caller.
export function moveActiveBy(offset: number): void { const c = ctx(); if (!c?.active || !canMoveActiveBy(offset)) return; c.s.run({ type: "MoveLayerBy", id: c.active.id, offset }); }
export function placeDropped(id: string, target: DropTarget, copy: boolean): void {
  const c = ctx(); if (!c) return;
  if (!c.engine.canPlace(c.doc.id, id, target.parent)) return;
  if (!copy) { c.s.run({type:"PlaceLayer",id,...target}); return; }
  const ids=c.selected.includes(id)?c.selected:[id];
  const originals=new Set(c.doc.layers.map(l=>l.id));
  if (!c.s.run({type:"DuplicateLayersTo",ids,...target})) return;
  const s=useEditor.getState(), doc=s.documents[c.doc.id];
  const roots=doc.layers.filter(l=>!originals.has(l.id)&&(!l.parentId||originals.has(l.parentId)));
  s.selectLayers(roots.map(l=>l.id),doc.activeLayerId);
}
export function setOpacityOfSelected(opacity: number): void { const c = ctx(); if (!c) return; c.s.run({ type: "SetLayersOpacity", ids: c.selected, opacity }); }
export function setBlendModeOfActive(mode: BlendMode): void { const c = ctx(); if (!c?.active || c.active.isGroup) return; c.s.run({ type: "SetLayerBlendMode", id: c.active.id, mode }); }
export function cycleBlendMode(forward: boolean): void {
  const c = ctx(); if (!c?.active || c.active.isGroup) return;
  const i = BLEND_MODES.indexOf(c.active.blendMode);
  setBlendModeOfActive(BLEND_MODES[(i + (forward ? 1 : BLEND_MODES.length - 1)) % BLEND_MODES.length]);
}
/** Image > Invert: immediate, one undo step, on the mask when the mask chip is selected. */
export function invertActive(): void {
  const c = ctx(); if (!c?.active || !canInvert()) return;
  const mask = c.s.maskSelected && c.active.hasMask;
  if (!mask && !c.active.hasPixels) return;
  c.s.run({ type: "InvertPixels", id: c.active.id, mask });
}
export function canInvert(): boolean {
  const c = ctx(); if (!c?.active || c.active.isGroup) return false;
  // An empty selection inverts nothing (`canInvert`, SelectionEdits.swift:77-83).
  if (c.doc.selection?.empty) return false;
  return (c.s.maskSelected && c.active.hasMask) || c.active.hasPixels;
}
/** Layer > New <kind> Adjustment. Each Grain layer gets its own pattern, and a Gradient Map
 * starts from the image's foreground to its background (LayerAdjustment.swift:191). */
export function addAdjustmentLayer(kind: AdjustmentKind): void {
  const c = ctx(); if (!c) return;
  const seed = Math.floor(Math.random() * 0xffffffff);
  const { foreground, background } = c.s.palette;
  const ends = kind === "Gradient Map" ? { shadows: colorTuple(foreground), highlights: colorTuple(background) } : { shadows: null, highlights: null };
  c.s.run({ type: "AddAdjustmentLayer", kind, seed, ...ends });
  // The new layer is active; open its panel straight away, as macOS does; Invert has nothing to
  // set, so it just applies (LayerAdjustment.swift:203-204).
  const created = activeLayer(useEditor.getState().documents[c.doc.id]);
  if (created?.adjustment && isEditableKind(kind)) useEditor.getState().beginAdjust({ kind, layerId: created.id, target: "adjustmentLayer" });
}
export function editAdjustmentLayer(id?: string): void {
  const c = ctx(); if (!c) return;
  const layer = id ? c.doc.layers.find((l) => l.id === id) : c.active;
  // Invert has nothing to set, so no panel (AdjustmentKind.isEditable, LayerAdjustment.swift:28).
  if (!layer?.adjustment || !isEditableKind(layer.adjustment.kind)) return;
  c.s.beginAdjust({ kind: layer.adjustment.kind, layerId: layer.id, target: "adjustmentLayer" });
}
export function canEditAdjustment(): boolean {
  const c = ctx();
  return !!c?.active?.adjustment && isEditableKind(c.active.adjustment.kind) && !c.s.panelOwnsDocument();
}
