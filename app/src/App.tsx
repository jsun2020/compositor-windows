import { useEffect, useRef, useState } from "react";
import { EngineClient } from "./engine/client";
import { JobClient } from "./engine/jobs";
import { BUILD_MARKER } from "./build-info";
import { installTestApi } from "./test-api";
import { useEditor } from "./state/store";
import { toggleFullscreen } from "./actions/view";
import { getBridge } from "./shell/bridge";
import { importImages, openProject } from "./actions/files";
import { useShortcuts } from "./shortcuts/useShortcuts";
import { CanvasView } from "./canvas/CanvasView";
import { MenuBar } from "./panels/MenuBar";
import { ProjectTabs } from "./panels/ProjectTabs";
import { LayersList } from "./panels/LayersList";
import { LayerProperties } from "./panels/LayerProperties";
import { ToolRail } from "./panels/ToolRail";
import { NewCanvasSheet } from "./sheets/NewCanvasSheet";
import { CommandSearchSheet } from "./sheets/CommandSearchSheet";
import { KeyboardShortcutsSheet } from "./sheets/KeyboardShortcutsSheet";
import { ColorProofSheet } from "./sheets/ColorProofSheet";
import { LightingSheet } from "./sheets/LightingSheet";
import { ExportAsSheet } from "./sheets/ExportAsSheet";
import { CanvasSizeSheet } from "./sheets/CanvasSizeSheet";
import { ImageSizeSheet } from "./sheets/ImageSizeSheet";
import { JpegExportSheet } from "./sheets/JpegExportSheet";
import { CropOptions } from "./panels/CropOptions";
import { MoveOptions } from "./panels/MoveOptions";
import { SelectionOptions } from "./panels/SelectionOptions";
import { GradientOptions } from "./panels/GradientOptions";
import { ShapeOptions } from "./panels/ShapeOptions";
import { SelectionAmountSheet } from "./sheets/SelectionAmountSheet";
import { TransformInspector } from "./panels/TransformInspector";
import { AdjustPanel } from "./panels/AdjustPanel";
import { UndrawnNotice } from "./panels/UndrawnNotice";
import { ColorPickerPanel } from "./panels/ColorPickerPanel";
import { BrushOptions } from "./panels/BrushOptions";
import { ContentFillPanel } from "./panels/ContentFillPanel";
import {TextPanel} from "./panels/TextPanel";
import {EffectsPanel} from "./panels/EffectsPanel";
import {MovieTimeline} from "./panels/MovieTimeline";
import {GifTimeline} from "./panels/GifTimeline";
import "./styles.css";
import "./appearance.css";
import {GridSettings} from "./panels/GridSettings";
import {SettingsSheet} from "./sheets/SettingsSheet";
import {initializeControl} from "./shell/editor-control";

export function App() {
  const [ready, setReady] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // Cached once instead of re-read from JSX on every render (see the loadedRef note
  // below for why a second live wasm call at the wrong moment is unsafe here).
  const [version, setVersion] = useState("");
  const sheet = useEditor((s) => s.sheet);
  const documentSize = useEditor(s=>{
    const doc=s.activeId?s.documents[s.activeId]:null;
    if(!doc)return "";
    const draft=s.selectionDraft?.isMarquee?s.selectionDraft.points:null;
    const bounds=draft?.length===4?{width:Math.abs(draft[2].x-draft[0].x),height:Math.abs(draft[2].y-draft[0].y)}:doc.selection?.bounds;
    return ` · ${doc.width} × ${doc.height} px`+(bounds?` · Selection ${Math.round(bounds.width)} × ${Math.round(bounds.height)} px`:"")
      +(doc.selection?.feather?` · Feather ${doc.selection.feather} px`:"");
  });
  const canvasOnly=useEditor(s=>s.canvasOnly);
  const activeId=useEditor(s=>s.activeId);
  useEffect(()=>{if(canvasOnly&&!activeId)void toggleFullscreen();},[canvasOnly,activeId]);
  const banner = useEditor((s) => s.error);
  // File operations also block edits until their guarded work has finished.
  // Keep that lock visible, including the final recent-file registration.
  const working = useEditor((s) => s.working || s.busy);
  // React 18 StrictMode double-invokes effects in dev (which is what `pnpm dev` - and
  // so every e2e run - uses). This effect has no cleanup, so without a guard that
  // double-invoke calls EngineClient.load() twice, constructing two WasmEngine
  // instances that share one wasm module/memory. Only the second is ever stored, so the
  // first sits orphaned; whenever V8 later garbage-collects it, wasm-bindgen's
  // generated finalizer frees its pointer, which corrupts the live instance's
  // Rc-refcount bookkeeping (they share the same underlying allocator) and the next
  // unrelated wasm call - wherever it happens to land - crashes with a "recursive use
  // of an object" / "unreachable" panic. That matched what we saw: a crash on
  // `.version()` after opening the New Canvas sheet, and, once that specific repeated
  // call was removed, the identical crash simply relocated to the next wasm call
  // (`newDocument` from Create). The `loadedRef` guard makes `EngineClient.load()` run
  // exactly once, which removes the orphaned instance (and the dangling finalizer)
  // entirely instead of papering over one crash site.
  const loadedRef = useRef(false);
  useEffect(() => {
    if (loadedRef.current) return;
    loadedRef.current = true;
    Promise.all([EngineClient.load(), getBridge()]).then(([engine, bridge]) => {
      useEditor.getState().setEngine(engine); useEditor.getState().setBridge(bridge);
      // The job worker: a second engine for work on one layer off the UI thread (engine jobs.rs).
      const jobs = new JobClient(engine.module, () => new Worker(new URL("./engine/job-worker.ts", import.meta.url), { type: "module" }));
      useEditor.getState().setJobs(jobs);
      installTestApi({ engine, bridge, store: useEditor });
      bridge.onFileDrop((paths, position) => {
        const projects = paths.filter((p) => p.toLowerCase().endsWith(".comp"));
        const images = paths.filter((p) => !p.toLowerCase().endsWith(".comp"));
        for (const p of projects) void openProject(p);
        if (images.length) {
          const s = useEditor.getState();
          const view = position ? { x: position.x / (bridge.positionIsPhysical ? window.devicePixelRatio || 1 : 1), y: position.y / (bridge.positionIsPhysical ? window.devicePixelRatio || 1 : 1) } : null;
          const tabs = document.querySelector(".tabs")?.getBoundingClientRect();
          const separateCanvases = !!(view && tabs && view.x >= tabs.left && view.x <= tabs.right && view.y >= tabs.top && view.y <= tabs.bottom);
          let at: { x: number; y: number } | undefined;
          if (view && s.activeId && !separateCanvases) {
            const el = document.querySelector('[data-testid="canvas-view"]') as HTMLElement | null;
            const r = el?.getBoundingClientRect();
            if (r) {
              // Tauri reports drop positions in physical pixels relative to the window; the
              // mock bridge (used in tests) already reports CSS pixels.
              const d = s.documents[s.activeId];
              at = s.viewports[s.activeId].documentPoint({ x: view.x - r.left, y: view.y - r.top }, { width: d.width, height: d.height });
            }
          }
          void importImages(images, at, separateCanvases);
        }
      });
      // Started now, not by the first large edit (final review F2), and last: a worker that cannot be
      // made (`new Worker` throws) must not stop the rest of startup. It says why in the banner; each
      // large edit then tries again, and fails with its own message.
      try { jobs.warm(); }
      catch (e) { useEditor.getState().setError(`The job worker could not start: ${e instanceof Error ? e.message : String(e)}`); }
      setVersion(engine.version());
      setReady(true);
      void initializeControl().catch(e=>useEditor.getState().setError(String(e)));
    }).catch((e) => setError(String(e)));
  }, []);
  useShortcuts();
  if (error) return <div data-testid="engine-error">Engine failed to load: {error}</div>;
  if (!ready) return <div data-testid="engine-loading">Loading engine...</div>;
  return (
    <div className={"app"+(canvasOnly?" canvas-only":"")} onKeyDownCapture={e=>{
      const el=e.target;
      if(el instanceof HTMLInputElement && el.type==="number" && !el.readOnly && !el.disabled && el.step!=="any" &&
         el.closest(".adjust-panel") && (e.key==="ArrowUp" || e.key==="ArrowDown")){
        e.preventDefault();e.stopPropagation();
        if(e.key==="ArrowUp")el.stepUp(e.shiftKey?10:1);else el.stepDown(e.shiftKey?10:1);
        el.dispatchEvent(new Event("input",{bubbles:true}));
      }
      if((e.ctrlKey||e.metaKey)&& e.key==="," && !useEditor.getState().sheet){e.preventDefault();useEditor.getState().openSheet({kind:"settings"});}
    }}>
      <MenuBar />
      <ProjectTabs />
      <CropOptions />
      <MoveOptions />
      <SelectionOptions />
      <GradientOptions />
      <ShapeOptions />
      <BrushOptions />
      <TransformInspector />
      <div className="workspace">
        <ToolRail />
        <CanvasView />
        <div className="right-column">
          <LayerProperties />
          <LayersList />
        </div>
      </div>
      <GifTimeline />
      <MovieTimeline />
      <AdjustPanel />
      <ContentFillPanel />
      <TextPanel />
      <EffectsPanel />
      <ColorPickerPanel />
      <UndrawnNotice />
      <div className="status" data-testid="engine-ready">Compositor engine {version} ({BUILD_MARKER}){documentSize}{working && <span data-testid="working"> - Working...</span>}</div>
      {banner && <div data-testid="error-banner" className="error-banner">{banner}<button onClick={() => useEditor.getState().setError(null)}>Dismiss</button></div>}
      {sheet?.kind === "gridSettings" && <GridSettings />}
      {sheet?.kind === "settings" && <SettingsSheet />}
      {sheet?.kind === "new" && <NewCanvasSheet />}
      {sheet?.kind === "searchCommands" && <CommandSearchSheet />}
      {sheet?.kind === "keyboardShortcuts" && <KeyboardShortcutsSheet />}
      {sheet?.kind === "colorProof" && <ColorProofSheet />}
      {sheet?.kind === "lighting" && <LightingSheet kind={sheet.effect} />}
      {sheet?.kind === "exportAs" && <ExportAsSheet />}
      {sheet?.kind === "canvasSize" && <CanvasSizeSheet />}
      {sheet?.kind === "imageSize" && <ImageSizeSheet />}
      {sheet?.kind === "jpeg" && <JpegExportSheet />}
      {sheet?.kind === "selectionAmount" && <SelectionAmountSheet operation={sheet.operation} />}
    </div>
  );
}
