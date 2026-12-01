import { exportSelectedLayers } from "../actions/files";
import {beginProjectLayerDrag,endProjectLayerDrag} from "../actions/project-copy";
import { useState, useEffect, useRef, type DragEvent } from "react";
import { useEditor } from "../state/store";
import type { LayerState } from "../engine/types";
import { layerRows, filteredLayerRows, LAYER_FILTERS, type LayerFilter, dropTarget, type Row } from "./layer-rows";
import { activeLayer } from "../state/selection";
import { ContextMenu, type MenuItem } from "./ContextMenu";
import { clippingTitle, toggleSelectedVisibility, addFolder, addMaskToActive, canClipActive, deleteSelected, duplicateSelected, editAdjustmentLayer, flipSelected, groupSelected, loadSelection, mergeSelected, mergeTitle, placeDropped, toggleClippingOfActive, ungroupActive } from "../actions/layers";

/** Ctrl-click on a thumbnail loads it as a selection, Ctrl-Shift adds and Ctrl-Alt subtracts
 * (`loadMode`, NativeLayerList.swift:1007-1019, :1235-1238); Ctrl-click elsewhere in a row still
 * multi-selects. A folder's or a pixel-less layer's content thumbnail has nothing to load: the
 * click is taken and nothing happens, where the Mac beeps (MaskTracing.swift:88-89), rather than
 * an engine refusal in the banner (final review M3). True when the click was a load. */
function loadOnCtrlClick(e: React.MouseEvent, layer: LayerState, mask: boolean): boolean {
  if (!(e.ctrlKey || e.metaKey)) return false;
  if (!mask && (layer.isGroup || !layer.hasPixels)) return true;
  loadSelection(layer.id, mask, e.altKey ? "Subtract" : e.shiftKey ? "Add" : "Replace");
  return true;
}

type Zone = "above" | "below" | "into";
function zoneFor(e: DragEvent, row: Row): Zone {
  const r = (e.currentTarget as HTMLElement).getBoundingClientRect(); const y = (e.clientY - r.top) / r.height;
  if (row.layer.isGroup && y > 0.25 && y < 0.75) return "into";
  return y < 0.5 ? "above" : "below";
}

export function LayersList() {
  const s = useEditor();
  const doc = s.activeId ? s.documents[s.activeId] : null;
  const list=useRef<HTMLDivElement>(null);
  const [query, setQuery] = useState("");
  const [searching, setSearching] = useState(false);
  const [filtering, setFiltering] = useState(false);
  const [kinds, setKinds] = useState<LayerFilter[]>([]);
  const middle = useRef<{pointer: number; y: number} | null>(null);
  useEffect(()=>{ if(doc?.activeLayerId)list.current?.querySelector<HTMLElement>(`[data-layer-id="${doc.activeLayerId}"]`)?.scrollIntoView?.({block:"nearest"}); },[doc?.activeLayerId,s.activeId,s.collapsed]);
  const collapsed = s.activeId ? s.collapsed[s.activeId] ?? [] : [];
  const [renaming, setRenaming] = useState<{ id: string; name: string } | null>(null);
  const [menu, setMenu] = useState<{ x: number; y: number } | null>(null);
  const [drag, setDrag] = useState<{ id: string; copy:boolean } | null>(null);
  const [over, setOver] = useState<{ index: number; zone: Zone } | null>(null);
  // The Delete/Backspace key is handled by the global shortcut hook (delete-layer in
  // keymap.ts / useShortcuts.ts) so it is routed through exactly one place; this panel
  // no longer has its own window key listener for it.
  if (!doc) return <div className="layers" />;
  const rows = filteredLayerRows(doc, collapsed, query, kinds, s.selectedLayerIds);
  // Drop placement is computed against every sibling, including rows hidden by the filter.
  const allRows = layerRows(doc, query || kinds.length ? [] : collapsed);
  const targetFor = (row: Row, zone: Zone) => dropTarget(allRows, allRows.findIndex(r => r.layer.id === row.layer.id), zone);
  // The highlight must promise only drops the engine will accept: dragging a folder into its
  // own subtree, or onto the row it already sits above, is refused by `place_layer` and used
  // to light up anyway, so the row moved back after the drop with no explanation.
  const canDropOn = (id: string, index: number, zone: Zone): boolean => {
    if (!s.engine) return false;
    const target = targetFor(rows[index], zone);
    if (target.above === id && !drag?.copy) return false;
    return s.engine.canPlace(doc.id, id, target.parent);
  };
  const select = (e: React.MouseEvent, row: Row) => {
    const id = row.layer.id;
    if (e.shiftKey && doc.activeLayerId) {
      const a = rows.findIndex((r) => r.layer.id === doc.activeLayerId), b = rows.findIndex((r) => r.layer.id === id);
      const [lo, hi] = a < b ? [a, b] : [b, a];
      s.selectLayers(rows.slice(lo, hi + 1).map((r) => r.layer.id), doc.activeLayerId);
    } else if (e.ctrlKey || e.metaKey) {
      const next = s.selectedLayerIds.includes(id) ? s.selectedLayerIds.filter((x) => x !== id) : [...s.selectedLayerIds, id];
      s.selectLayers(next, next.includes(id) ? id : next[0] ?? null);
    } else if (!s.selectedLayerIds.includes(id) || s.selectedLayerIds.length !== 1) s.selectLayers([id], id);
  };
  const menuItems = (): MenuItem[] => [
    { id: "export-layers", label: s.selectedLayerIds.length > 1 ? "Export Layers as PNGs…" : "Export Layer as PNG…", run: () => void exportSelectedLayers() },
    { id: "visibility", label: (doc?.layers.find(l => l.id === doc.activeLayerId)?.visible === false ? "Show " : "Hide ") + (s.selectedLayerIds.length > 1 ? "Layers" : "Layer"), run: toggleSelectedVisibility },
    { id: "duplicate", label: s.selectedLayerIds.length > 1 ? "Duplicate Layers" : "Duplicate Layer", run: () => duplicateSelected() },
    { id: "group", label: "Group Layers", run: groupSelected },
    // A folder right-clicked can be ungrouped (NativeLayerList.swift:159-165 at v1.4.5).
    ...(activeLayer(doc)?.isGroup ? [{ id: "ungroup", label: "Ungroup Layers", run: ungroupActive }] : []),
    { id: "merge", label: mergeTitle(), run: mergeSelected },
    "separator",
    { id: "mask-reveal", label: "Add Mask (Reveal All)", run: () => addMaskToActive(true) },
    { id: "mask-hide", label: "Add Mask (Hide All)", run: () => addMaskToActive(false) },
    { id: "clip", label: clippingTitle(), run: toggleClippingOfActive, disabled: !canClipActive() },
    "separator",
    { id: "flip-h", label: "Flip Horizontal", run: () => flipSelected(true) },
    { id: "flip-v", label: "Flip Vertical", run: () => flipSelected(false) },
    "separator",
    { id: "delete", label: "Delete", run: deleteSelected },
  ];
  return (
    <div className="layers">
      <div className="layers-header">
        {searching ? <input autoFocus aria-label="Search layers by name" placeholder="Search layers" value={query}
          onChange={e => setQuery(e.target.value)} onKeyDown={e => { if (e.key === "Escape") { e.stopPropagation(); if (query) setQuery(""); else setSearching(false); } }} /> : <span>Layers</span>}
        <button aria-label={searching ? "Close layer search" : "Search layers"} onClick={() => { setSearching(!searching); setQuery(""); }}>{searching ? "×" : "⌕"}</button>
        <button aria-label="Filter the layer list" aria-expanded={filtering} aria-pressed={kinds.length > 0} onClick={() => setFiltering(!filtering)}>≡</button>
      </div>
      {filtering && <fieldset className="layer-filters"><legend>Show layers</legend>
        <label><input type="checkbox" checked={!kinds.length} onChange={() => setKinds([])} />All Layers</label>
        {LAYER_FILTERS.map(kind => <label key={kind}><input type="checkbox" checked={kinds.includes(kind)}
          onChange={e => setKinds(e.target.checked ? [...kinds, kind] : kinds.filter(k => k !== kind))} />{kind === "selected" ? "Selected" : kind[0].toUpperCase() + kind.slice(1) + "s"}</label>)}
      </fieldset>}
      <div className="layer-rows" ref={list} onDragLeave={() => setOver(null)}
        onPointerDownCapture={e => { if (e.button !== 1) return; e.preventDefault(); e.stopPropagation(); middle.current = {pointer:e.pointerId,y:e.clientY}; e.currentTarget.setPointerCapture(e.pointerId); e.currentTarget.style.cursor="grabbing"; }}
        onPointerMove={e => { const drag=middle.current; if (!drag || drag.pointer!==e.pointerId) return; e.currentTarget.scrollTop += drag.y-e.clientY; drag.y=e.clientY; }}
        onPointerUp={e => { if (middle.current?.pointer!==e.pointerId) return; middle.current=null; e.currentTarget.releasePointerCapture(e.pointerId); e.currentTarget.style.cursor=""; }}
        onLostPointerCapture={e => { middle.current=null; e.currentTarget.style.cursor=""; }} onAuxClick={e => { if(e.button===1)e.preventDefault(); }}>
        {rows.map((row, index) => {
          const l = row.layer; const selected = s.selectedLayerIds.includes(l.id);
          return (
            <div key={l.id} data-testid="layer-row" data-layer-id={l.id} data-depth={row.depth} aria-selected={selected}
              data-drop-zone={over?.index === index ? over.zone : undefined}
              className={"layer-row" + (selected ? " selected" : "") + (l.id === doc.activeLayerId ? " active" : "") + (row.visible ? "" : " dimmed")}
              style={{ paddingLeft: 8 + row.depth * 14, opacity:drag?.id === l.id ? .5 : undefined }} draggable
              onClick={(e) => select(e, row)}
              onDoubleClick={() => { if (l.adjustment) editAdjustmentLayer(l.id); else setRenaming({ id: l.id, name: l.name }); }}
              onContextMenu={(e) => { e.preventDefault(); if (!selected) s.selectLayers([l.id], l.id); setMenu({ x: e.clientX, y: e.clientY }); }}
              onDragStart={(e) => { beginProjectLayerDrag(e.dataTransfer,l.id); setDrag({ id: l.id, copy:e.altKey }); e.dataTransfer.setData("text/plain", l.id); e.dataTransfer.effectAllowed = "copyMove"; }}
              onDragOver={(e) => {
                if (!drag || drag.id === l.id) return;
                const zone = zoneFor(e, row);
                if (!canDropOn(drag.id, index, zone)) { e.dataTransfer.dropEffect = "none"; setOver(null); return; }
                e.preventDefault(); setOver({ index, zone });
              }}
              onDrop={(e) => { e.preventDefault(); if (!drag) return; const zone = zoneFor(e, row); placeDropped(drag.id, targetFor(rows[index], zone), drag.copy || e.altKey); setDrag(null); setOver(null); }}
              onDragEnd={() => { endProjectLayerDrag(); setDrag(null); setOver(null); }}>
              {l.isGroup ? <button data-testid={`collapse-${l.id}`} className="disclosure" onClick={(e) => { e.stopPropagation(); s.toggleCollapsed(l.id); }}>{row.collapsed ? ">" : "v"}</button> : <span className="disclosure-space" />}
              <input type="checkbox" aria-label={`Visible ${l.name}`} checked={l.visible && (!l.maskSourceId || doc?.layers.find(base=>base.id===l.maskSourceId)?.visible!==false)} onClick={(e) => e.stopPropagation()} onChange={(e) => {
                const base=doc?.layers.find(b=>b.id===l.maskSourceId);
                if(base && !base.visible && e.target.checked){
                  s.run({type:"SetLayersVisible",ids:doc!.layers.filter(row=>row.id===base.id || row.maskSourceId===base.id).map(row=>row.id),visible:true});
                }else s.run({type:"SetLayerVisible",id:l.id,visible:e.target.checked});
              }} />
              {l.maskSourceId && <span className="clip-arrow" title="Clipped to the layer below">{">"}</span>}
              {/* "content", not "pixels": the latter's letters collide with the Transform inspector's
                  single-letter "X" field under Playwright's substring accessible-name matching
                  (getByLabel("X") would otherwise also match "... pixels"). */}
              {l.adjustment
                ? <button data-testid={`adjustment-chip-${l.id}`} className="chip chip-adjustment" aria-label={`${l.adjustment.kind} adjustment`}
                    aria-pressed={l.id === doc.activeLayerId} onClick={(e) => { e.stopPropagation(); s.selectLayers([l.id], l.id); }} />
                : <button data-testid={`target-pixels-${l.id}`} className={"chip" + (l.isGroup ? " chip-folder" : " chip-pixels")} aria-label={`${l.name} content`} aria-pressed={l.id === doc.activeLayerId && !s.maskSelected} onClick={(e) => { e.stopPropagation(); if (loadOnCtrlClick(e, l, false)) return; s.selectLayers([l.id], l.id); s.setMaskSelected(false); }} />}
              {l.hasMask && <button data-testid={`target-mask-${l.id}`} className={"chip chip-mask" + (l.maskEnabled ? "" : " disabled")} aria-label={`${l.name} mask`} aria-pressed={l.id === doc.activeLayerId && s.maskSelected} onClick={(e) => { e.stopPropagation(); if (loadOnCtrlClick(e, l, true)) return; s.selectLayers([l.id], l.id); s.setMaskSelected(true); }} />}
              {renaming?.id === l.id ? (
                <input autoFocus value={renaming.name} onClick={(e) => e.stopPropagation()} onChange={(e) => setRenaming({ id: l.id, name: e.target.value })}
                  onBlur={() => { if (renaming.name.trim()) s.run({ type: "RenameLayer", id: l.id, name: renaming.name.trim() }); setRenaming(null); }}
                  onKeyDown={(e) => { if (e.key === "Enter") (e.target as HTMLInputElement).blur(); if (e.key === "Escape") setRenaming(null); }} />
              ) : <span className="layer-name">{l.name}</span>}
            </div>
          );
        })}
      </div>
      <div className="layers-footer">
        <button data-testid="layer-add" title="New layer" onClick={() => s.run({ type: "AddBlankLayer" })}>+</button>
        <button data-testid="layer-add-folder" title="New folder" onClick={addFolder}>[ ]</button>
        {/* LayerMaskMenu.swift:9-14 at v1.4.5: reveals, Alt-click (the Mac's Option-click) the opposite. */}
        <button data-testid="layer-add-mask" title={doc.selection ? "Add layer mask revealing the selection (Alt-click to hide it)" : "Add layer mask (Alt-click for a black mask)"}
          onClick={(e) => addMaskToActive(!e.altKey)}>M</button>
        <button data-testid="layer-delete" title="Delete" onClick={deleteSelected}>x</button>
      </div>
      {menu && <ContextMenu at={menu} items={menuItems()} onClose={() => setMenu(null)} />}
    </div>
  );
}
