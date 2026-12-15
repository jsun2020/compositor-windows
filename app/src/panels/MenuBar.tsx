import {grid,saveGrid} from "../tools/layout-grid";
import { extractDepth } from "../actions/depth";
import { exportSelectedLayers } from "../actions/files";
import { useEffect, useState } from "react";
import { FILTER_TITLES } from "../state/adjust-edit";
import { useEditor } from "../state/store";
import { canRedoPanel, canUndoPanel, hasPanelUndo } from "../state/panel-undo";
import { importFolder, importImages, openProject } from "../actions/files";
import { runAction } from "../shortcuts/useShortcuts";
import { activeLayer } from "../state/selection";
import {
  addAdjustmentLayer, addMaskToActive, blurMaskOfActive, canClipActive, canEditAdjustment, canInvert, canMoveActiveBy, canPaint,
  canConvertSelectedDepth, convertSelectedDepth, toggleSelectedVisibility, clippingTitle,
  deleteMaskOfActive, deleteSelected, editAdjustmentLayer, fillMaskOfActive, flipSelected, invertMaskOfActive,
  loadSelection, mergeTitle, toggleMaskEnabled, toggleMaskLink, canUngroupActive,
} from "../actions/layers";
import { ADJUSTMENT_KINDS, isEditableKind } from "../engine/types";
import { canCopyPixels, pastePixels } from "../actions/clipboard";
import { beginContentFill,canContentFill } from "../actions/content-fill";
import {canEditText,editActiveText} from "../actions/text";
import {canEditEffects,beginEffects} from "../actions/effects";

export type Item = { id: string; label: string; run(): void; enabled?: boolean; checked?: boolean } | "separator";

export function commandMenus(s: ReturnType<typeof useEditor.getState>, recent: string[] = []): {title:string;items:Item[]}[] {
  const hasDoc = s.activeId !== null;
  // Computed once, guarded, and reused below so an item's `enabled` flag never has to
  // index `s.documents` with a possibly-null activeId (which threw when no document was open).
  const activeDoc = s.activeId ? s.documents[s.activeId] : null;
  const active = activeDoc ? activeLayer(activeDoc) : null;
  const hasMask = !!active?.hasMask;
  // An open panel owns the document (store.panelOwnsDocument): every item that would record
  // history, change the layers or open a sheet greys out until it is applied or cancelled.
  const editable = hasDoc && !s.panelOwnsDocument();

  // Refetch only when the bridge changes, the open-document list changes, or a file
  // action explicitly records a new recent package (`recentTick`) - not on every store
  // update via `s.documents`, which changed on nearly every edit and refetched recents
  // far more often than they could actually change.

  return [
    { title: "File", items: [
      {id:"settings",label:"Settings...",run:()=>s.openSheet({kind:"settings"}),enabled:!s.panelOwnsDocument()},
      { id: "keyboard-shortcuts", label: "Keyboard Shortcuts...",run:()=>s.openSheet({kind:"keyboardShortcuts"}),enabled:!s.panelOwnsDocument()},
      { id: "new", label: "New Canvas...", run: () => runAction("new"), enabled: !s.panelOwnsDocument() },
      { id: "open", label: "Open Project...", run: () => runAction("open") },
      ...recent.map((p, i) => ({ id: `recent-${i}`, label: `Open Recent: ${s.bridge!.baseName(p)}`, run: () => void openProject(p) })),
      // No keyboard shortcut (and so no ActionId) covers importing images, so this one
      // keeps calling the action directly instead of going through runAction.
      { id: "import", label: "Import Images...", run: () => void importImages(), enabled: !s.panelOwnsDocument() },
      { id:"import-folder",label:"Import Image Folder...",run:()=>void importFolder(),enabled:!s.panelOwnsDocument() && !!s.bridge?.pickImportFolder },
      "separator",
      { id: "save", label: "Save", run: () => runAction("save"), enabled: hasDoc },
      { id: "save-as", label: "Save As...", run: () => runAction("save-as"), enabled: hasDoc },
      { id: "export-as", label: "Export As...", run: () => runAction("export-as"), enabled: editable },
      { id: "export-layers", label: s.selectedLayerIds.length > 1 ? "Export Layers as PNGs…" : "Export Layer as PNG…", run: () => void exportSelectedLayers(), enabled: editable && !!active },
      { id: "export-png", label: "Export PNG...", run: () => runAction("export-png"), enabled: hasDoc },
      { id: "export-jpeg", label: "Export JPEG...", run: () => runAction("export-jpeg"), enabled: editable },
      "separator",
      { id: "close", label: "Close", run: () => runAction("close"), enabled: hasDoc },
    ] },
    { title: "Edit", items: [
      {id:"search-commands",label:"Search Commands...",run:()=>runAction("search-commands"),enabled:!s.panelOwnsDocument()},
      // A pending transform owns the gesture: macOS's `canUseHistory` requires
      // `transformEdit == nil`, so both items grey out until it commits or cancels. An open panel
      // makes both inert as well (store.undo/redo), so they grey out for it too.
      // A filter's or Hue/Saturation's open panel undoes its own settings (panel-undo.ts), not the document.
      { id: "undo", label: "Undo", run: () => runAction("undo"), enabled: s.adjustEdit && hasPanelUndo(s.adjustEdit) ? canUndoPanel(s.adjustEdit) : editable && !s.transformEdit && (!!activeDoc?.canUndo || !!s.gradientEdit) },
      { id: "redo", label: "Redo", run: () => runAction("redo"), enabled: s.adjustEdit && hasPanelUndo(s.adjustEdit) ? canRedoPanel(s.adjustEdit) : editable && !s.transformEdit && !!activeDoc?.canRedo },
      "separator",
      { id: "cut", label: "Cut", run: () => runAction("cut"), enabled: editable && canCopyPixels() },
      { id: "copy", label: "Copy", run: () => runAction("copy"), enabled: editable && canCopyPixels() },
      { id: "copy-merged", label: "Copy Merged", run: () => runAction("copy-merged"), enabled: editable && canCopyPixels(true) },
      { id: "paste", label: "Paste", run: () => runAction("paste"), enabled: !s.panelOwnsDocument() },
      { id: "paste-new-canvas", label: "Paste as New Canvas", run: () => void pastePixels(true), enabled: !s.panelOwnsDocument() },
      { id: "transform", label: activeDoc?.selection ? "Transform Selection" : "Free Transform", run: () => runAction("transform"), enabled: editable && !s.transformEdit },
      "separator",
      { id: "fill-foreground", label: "Fill with Foreground Color", run: () => runAction("fill-foreground"), enabled: editable && canPaint() },
      { id: "fill-background", label: "Fill with Background Color", run: () => runAction("fill-background"), enabled: editable && canPaint() },
      { id:"content-fill",label:"Content-Aware Fill...",run:()=>void beginContentFill(),enabled:canContentFill() },
    ] },
    { title: "Layer", items: [
      {id:"layer-edit-text",label:"Edit Text...",run:editActiveText,enabled:canEditText()},
      {id:"layer-effects",label:"Layer Effects...",run:beginEffects,enabled:canEditEffects()},
      { id: "layer-new", label: "New Layer", run: () => runAction("new-layer"), enabled: editable },
      { id: "layer-new-folder", label: "New Folder", run: () => runAction("new-folder"), enabled: editable },
      { id: "layer-visibility", label: (active?.visible === false ? "Show " : "Hide ") + (s.selectedLayerIds.length > 1 ? "Layers" : "Layer"), run: toggleSelectedVisibility, enabled: editable && !!active },
      { id: "layer-duplicate", label: activeDoc?.selection ? "Layer via Copy" : "Duplicate Layer", run: () => runAction("duplicate"), enabled: editable },
      { id: "layer-group", label: "Group Layers", run: () => runAction("group"), enabled: editable },
      { id: "layer-ungroup", label: "Ungroup Layers", run: () => runAction("ungroup"), enabled: editable && canUngroupActive() },
      { id: "layer-merge", label: mergeTitle(), run: () => runAction("merge"), enabled: editable },
      "separator",
      ...ADJUSTMENT_KINDS.map((kind) => ({
        id: `layer-adjustment-${kind.toLowerCase().replace(/[^a-z]+/g, "-")}`,
        // "..." only where a panel follows, as the Mac's menu (CompositorApp.swift:271).
        label: `New ${kind} Adjustment${isEditableKind(kind) ? "..." : ""}`, run: () => addAdjustmentLayer(kind), enabled: editable,
      })),
      { id: "layer-edit-adjustment", label: "Edit Adjustment...", run: () => editAdjustmentLayer(), enabled: canEditAdjustment() },
      "separator",
      { id: "layer-mask-reveal", label: "Add Mask (Reveal All)", run: () => addMaskToActive(true), enabled: editable && !!active && !hasMask },
      { id: "layer-mask-hide", label: "Add Mask (Hide All)", run: () => addMaskToActive(false), enabled: editable && !!active && !hasMask },
      { id: "layer-mask-delete", label: "Delete Mask", run: () => deleteMaskOfActive(), enabled: editable && hasMask },
      { id: "layer-mask-toggle", label: active?.maskEnabled === false ? "Enable Mask" : "Disable Mask", run: () => toggleMaskEnabled(), enabled: editable && hasMask },
      { id: "layer-mask-link", label: active?.maskLinked === false ? "Link Mask" : "Unlink Mask", run: () => toggleMaskLink(), enabled: editable && hasMask },
      { id: "layer-mask-invert", label: "Invert Mask", run: () => invertMaskOfActive(), enabled: editable && hasMask },
      { id: "layer-mask-fill-white", label: "Fill Mask White", run: () => fillMaskOfActive(true), enabled: editable && hasMask },
      { id: "layer-mask-fill-black", label: "Fill Mask Black", run: () => fillMaskOfActive(false), enabled: editable && hasMask },
      { id: "layer-mask-blur", label: "Blur/Feather Mask...", run: () => blurMaskOfActive(), enabled: editable && hasMask },
      "separator",
      { id: "layer-clip", label: clippingTitle(), run: () => runAction("clip"), enabled: editable && canClipActive() },
      "separator",
      { id: "layer-flip-h", label: "Flip Layer Horizontal", run: () => flipSelected(true), enabled: editable },
      { id: "layer-flip-v", label: "Flip Layer Vertical", run: () => flipSelected(false), enabled: editable },
      { id: "layer-up", label: "Bring Forward", run: () => runAction("layer-up"), enabled: editable && canMoveActiveBy(1) },
      { id: "layer-down", label: "Send Backward", run: () => runAction("layer-down"), enabled: editable && canMoveActiveBy(-1) },
      "separator",
      { id: "layer-delete", label: "Delete Layer", run: () => deleteSelected(), enabled: editable },
    ] },
    // Select (CompositorApp.swift:194-230): Subject is Apple Vision and not in this port.
    { title: "Select", items: [
      { id: "select-all", label: "All", run: () => runAction("select-all"), enabled: editable },
      { id: "select-deselect", label: "Deselect", run: () => runAction("deselect"), enabled: editable && !!activeDoc?.selection },
      { id: "select-inverse", label: "Inverse", run: () => runAction("select-inverse"), enabled: editable && !!activeDoc?.selection },
      { id: "select-layer-pixels", label: "Layer's Pixels", run: () => loadSelection(active!.id, false), enabled: editable && !!active && !active.isGroup && active.hasPixels },
      { id: "select-mask-black", label: "Mask's Black Areas", run: () => loadSelection(active!.id, true), enabled: editable && hasMask },
      "separator",
      ...(["Expand", "Contract", "Feather"] as const).map((operation) => ({
        id: `select-${operation.toLowerCase()}`, label: `${operation}...`, run: () => s.openSheet({ kind: "selectionAmount", operation }),
        enabled: editable && s.hasSelection() && !s.selectionDraft,
      })),
    ] },
    { title: "Filter", items: [
      {id:"filter-scanlines",label:"Scanlines...",run:()=>s.beginAdjust({kind:"Scanlines"}),enabled:s.canAdjust()},
      {id:"last-filter",label:s.lastFilter?`Last Filter: ${FILTER_TITLES[s.lastFilter.filter]}`:"Last Filter",run:()=>runAction("last-filter"),enabled:!!s.lastFilter&&s.canAdjust(s.lastFilter.filter)},
      "separator",
      { id: "rim-light", label: "Rim Light...", run: () => s.openSheet({kind:"lighting",effect:"rim"}), enabled:s.canAdjust() && !s.maskSelected },
      { id: "volumetric-light", label: "Volumetric Light...", run: () => s.openSheet({kind:"lighting",effect:"volume"}), enabled:s.canAdjust() && !s.maskSelected },
      { id: "extract-depth", label: "Extract Depth", run: () => void extractDepth(), enabled:editable && !!active?.hasPixels && !s.maskSelected && !s.working },
      { id: "filter-camera-raw", label: "Camera Raw...", run: () => s.beginAdjust({ kind: "CameraRaw" }), enabled: s.canAdjust() },
      { id: "filter-gaussian-blur", label: "Gaussian Blur...", run: () => s.beginAdjust({ kind: "GaussianBlur" }), enabled: s.canAdjust() },
      { id: "filter-lens-effects", label: "Lens Effects...", run: () => s.beginAdjust({ kind: "LensEffects" }), enabled: s.canAdjust() },
      { id: "filter-vignette", label: "Vignette...", run: () => s.beginAdjust({ kind: "Vignette" }), enabled: s.canAdjust("Vignette") },
      { id: "filter-tonal-contrast", label: "Tonal Contrast...", run: () => s.beginAdjust({ kind: "TonalContrast" }), enabled: s.canAdjust() },
      { id: "filter-sharpen", label: "Sharpen...", run: () => s.beginAdjust({ kind: "Sharpen" }), enabled: s.canAdjust() },
      { id: "filter-reduce-noise", label: "Reduce Noise...", run: () => s.beginAdjust({ kind: "ReduceNoise" }), enabled: s.canAdjust() },
      { id: "filter-bloom-glow", label: "Bloom / Glow...", run: () => s.beginAdjust({ kind: "BloomGlow" }), enabled: s.canAdjust() },
      { id: "filter-progressive-blur", label: "Progressive Blur...", run: () => s.beginAdjust({ kind: "ProgressiveBlur" }), enabled: s.canAdjust() },
      { id: "filter-rgb-split", label: "RGB Split...", run: () => s.beginAdjust({ kind: "RgbSplit" }), enabled: s.canAdjust() },
      { id: "filter-motion-blur", label: "Motion Blur...", run: () => s.beginAdjust({ kind: "MotionBlur" }), enabled: s.canAdjust() },
      { id: "filter-add-noise", label: "Add Noise...", run: () => s.beginAdjust({ kind: "AddNoise" }), enabled: s.canAdjust() },
      { id: "filter-lens-correction", label: "Lens Correction...", run: () => s.beginAdjust({ kind: "LensCorrection" }), enabled: s.canAdjust() },
    ] },
    { title: "Image", items: [
      { id: "canvas-size", label: "Canvas Size...", run: () => runAction("canvas-size"), enabled: editable },
      { id: "image-size", label: "Image Size...", run: () => runAction("image-size"), enabled: editable },
      "separator",
      { id: "image-levels", label: "Levels...", run: () => runAction("levels"), enabled: s.canAdjust() },
      { id: "image-curves", label: "Curves...", run: () => runAction("curves"), enabled: s.canAdjust() },
      { id: "image-hue-saturation", label: "Hue/Saturation...", run: () => runAction("hue-saturation"), enabled: s.canAdjust() },
      { id: "image-black-white", label: "Black & White...", run: () => s.beginAdjust({ kind: "Black & White" }), enabled: s.canAdjust() },
      { id: "image-color-balance", label: "Color Balance...", run: () => s.beginAdjust({ kind: "Color Balance" }), enabled: s.canAdjust() },
      { id: "image-exposure", label: "Exposure...", run: () => s.beginAdjust({ kind: "Exposure" }), enabled: s.canAdjust() },
      { id: "image-gradient-map", label: "Gradient Map...", run: () => s.beginAdjust({ kind: "Gradient Map" }), enabled: s.canAdjust() },
      { id: "image-grain", label: "Grain...", run: () => s.beginAdjust({ kind: "Grain" }), enabled: s.canAdjust() },
      ...(["Sixteen", "Eight"] as const).map(depth => ({
        id: depth === "Sixteen" ? "image-depth-sixteen" : "image-depth-eight",
        label: `Convert to ${depth === "Sixteen" ? 16 : 8}-Bit`,
        run: () => convertSelectedDepth(depth), enabled: editable && canConvertSelectedDepth(depth),
      })),
      { id: "image-invert", label: s.maskSelected ? "Invert Mask" : "Invert", run: () => runAction("invert"), enabled: editable && canInvert() },
      "separator",
      // Flip has no keyboard shortcut (and so no ActionId either); keep calling the
      // command directly, same as Import above.
      {id:"rotate-cw",label:"Rotate Canvas 90° Clockwise",run:()=>s.run({type:"RotateCanvas",clockwise:true}),enabled:editable},
      {id:"rotate-ccw",label:"Rotate Canvas 90° Counterclockwise",run:()=>s.run({type:"RotateCanvas",clockwise:false}),enabled:editable},
      { id: "flip-h", label: "Flip Canvas Horizontal", run: () => s.run({ type: "FlipCanvas", horizontal: true }), enabled: editable },
      { id: "flip-v", label: "Flip Canvas Vertical", run: () => s.run({ type: "FlipCanvas", horizontal: false }), enabled: editable },
    ] },
    { title: "View", items: [
      {id:"layout-grid",label:"Grid",checked:grid().visible,enabled:hasDoc,run:()=>{saveGrid({...grid(),visible:!grid().visible});s.invalidate();}},
      {id:"grid-settings",label:"Grid Settings...",enabled:hasDoc&&!s.panelOwnsDocument(),run:()=>s.openSheet({kind:"gridSettings"})},
      {id:"color-proof",label:"CMYK Proof...",run:()=>s.openSheet({kind:"colorProof"}),enabled:!s.panelOwnsDocument()},
      {id:"fullscreen",label:s.canvasOnly?"Exit Fullscreen":"Toggle Fullscreen",checked:s.canvasOnly,run:()=>runAction("fullscreen"),enabled:hasDoc},
      {id:"navigator",label:s.showsNavigator?"Hide Navigator":"Show Navigator",checked:s.showsNavigator,run:()=>useEditor.setState({showsNavigator:!s.showsNavigator}),enabled:hasDoc},
      { id: "zoom-in", label: "Zoom In", run: () => runAction("zoom-in"), enabled: hasDoc },
      { id: "zoom-out", label: "Zoom Out", run: () => runAction("zoom-out"), enabled: hasDoc },
      { id: "fit", label: "Fit on Screen", run: () => runAction("fit"), enabled: hasDoc },
      { id: "actual", label: "Actual Size", run: () => runAction("actual"), enabled: hasDoc },
      { id: "view-extras", label: s.tool === "move" ? "Show Transform Controls" : "Show Extras", checked:s.tool === "move" ? s.showTransformControls : !s.extrasHideGuides, run:s.toggleExtras, enabled:hasDoc },
      { id:"view-distances",label:"Show Distances",checked:s.showDistances,run:()=>useEditor.setState({showDistances:!s.showDistances,overlayTick:s.overlayTick+1}),enabled:hasDoc },
      { id: "view-guides", label: s.showGuides && !s.extrasHideGuides ? "Hide Guides" : "Show Guides", run: () => s.toggleGuides(), enabled: hasDoc },
    ] },
  ];
}

export function MenuBar() {
  const s=useEditor();
  const [recent,setRecent]=useState<string[]>([]);
  useEffect(()=>{s.bridge?.recentPackages().then(setRecent);},[s.bridge,s.order,s.recentTick]);
  const menus=commandMenus(s,recent);
  const [openMenu, setOpenMenu] = useState<string | null>(null);
  return (
    <div className="menubar" onMouseLeave={() => setOpenMenu(null)}>
      {menus.map((m) => (
        <div key={m.title} className="menu" onMouseEnter={() => openMenu && setOpenMenu(m.title)}>
          <button data-testid={`menubar-${m.title.toLowerCase()}`} onClick={() => setOpenMenu(openMenu === m.title ? null : m.title)}>{m.title}</button>
          {openMenu === m.title && (
            <div className="menu-items">
              {m.items.map((it, i) => it === "separator" ? <hr key={i} /> : (
                <button key={it.id} data-testid={`menu-${it.id}`} disabled={it.enabled === false || s.busy || s.working} onClick={() => { setOpenMenu(null); it.run(); }}>{it.checked !== undefined && <span aria-hidden="true" className="command-check">{it.checked ? "✓ " : "　"}</span>}{it.label}</button>
              ))}
            </div>
          )}
        </div>
      ))}
    </div>
  );
}
