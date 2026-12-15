import { openMovie, framePixels } from "../tools/movie";
import {useColorProof,chooseColorProfile,initializeColorProfiles} from "../state/color-proof";
import { BUSY_MESSAGE, useEditor } from "../state/store";
import {developCameraRaw,isCameraRaw} from "../sheets/RawDevelopSheet";
import {showImportConversions} from "../sheets/ImportReportSheet";
import { chooseProjectClose } from "../sheets/CloseProjectSheet";

function ctx() {
  const s = useEditor.getState();
  if (!s.engine || !s.bridge) throw new Error("Engine not ready");
  return { s, engine: s.engine, bridge: s.bridge };
}

async function guarded(work: () => Promise<void>): Promise<void> {
  const s = useEditor.getState();
  if (s.busy) return;
  // Nothing is opened or saved while an edit job's result is still to come (the Mac's isProjectBusy),
  // and the user is told why: a Ctrl+S, or the OK of a close prompt, that did nothing without a word
  // would read as saved (final review minor 4).
  if (s.working) { s.setError(BUSY_MESSAGE); return; }
  s.setBusy(true);
  try { await work(); }
  catch (e) { useEditor.getState().setError(e instanceof Error ? e.message : String(e)); }
  finally { useEditor.getState().setBusy(false); }
}

export function newCanvas(width: number, height: number, resolution = 72, background: number | undefined = undefined): void {
  const { s, engine } = ctx();
  const id = resolution === 72 && background === undefined ? engine.newDocument(width,height,true) : engine.newCanvas(width, height, resolution, background);
  s.openDocument(id);
  s.closeSheet();
}

export async function openProject(path?: string): Promise<void> {
  await guarded(async () => {
    const { s, engine, bridge } = ctx();
    const target = path ?? (await bridge.pickOpenPackage());
    if (!target) return;
    const existing = s.order.find((id) => s.documents[id].path === target);
    if (existing) { s.setActive(existing); return; }
    const files = await bridge.readPackage(target);
    const id = engine.openPackage(files, target);
    s.openDocument(id);
    await bridge.addRecentPackage(target);
    useEditor.getState().bumpRecent();
  });
}

async function saveTo(id: string, path: string): Promise<void> {
  const { s, engine, bridge } = ctx();
  const files = engine.savePackage(id);
  await bridge.writePackage(path, files);
  engine.markSaved(id, path);
  s.refresh(id);
  await bridge.addRecentPackage(path);
  useEditor.getState().bumpRecent();
}

/** Unguarded bodies shared by the guarded entry points, so none double-guards (sets busy /
 * routes errors to the banner twice). Each takes the document to save, which need not be the one
 * on screen: closing a background tab saves it without switching to it. */
async function saveFlow(id: string): Promise<void> {
  const doc = ctx().s.documents[id];
  if (!doc) return;
  if (doc.path) await saveTo(id, doc.path); else await saveAsFlow(id);
}

async function saveAsFlow(id: string): Promise<void> {
  const { s, bridge } = ctx();
  const doc = s.documents[id];
  if (!doc) return;
  const suggested = doc.path ? bridge.baseName(doc.path) : s.untitledNames[id] ?? "Untitled";
  const path = await bridge.pickSavePackage(suggested);
  if (path) await saveTo(id, path);
}

export async function saveProject(): Promise<void> {
  await guarded(async () => { const id = ctx().s.activeId; if (id) await saveFlow(id); });
}

export async function saveProjectAs(): Promise<void> {
  await guarded(async () => { const id = ctx().s.activeId; if (id) await saveAsFlow(id); });
}

export async function importImages(paths?: string[], at?: { x: number; y: number }, separateCanvases = false): Promise<void> {
  // Import records history through `Engine::edit`, not `store.run`, so it needs the panel guard
  // of its own. A panel is only ever open on a document, so a drop with none open, which creates
  // a new document, is never refused.
  if (useEditor.getState().panelOwnsDocument(true)) return;
  let cameraRawAfter:{doc:string;layer:string}|null=null;
  await guarded(async () => {
    // Import records history through `Engine::edit` without going through `store.run`, so the
    // commit that every other recording path gets has to happen here. Otherwise an import
    // during a pending distortion leaves the edit open across a structural change.
    useEditor.getState().commitTransform();
    // Likewise a pending gradient (fix round 1, I-1): an import must not land under it, or on a
    // document with none open.
    useEditor.getState().commitGradient();
    // On a large layer that sends the gradient to the job worker: the import waits, as a command
    // does, rather than land before the gradient's result (final review I-1).
    if (useEditor.getState().working) { useEditor.getState().setError(BUSY_MESSAGE); return; }
    const { s, engine, bridge } = ctx();
    const selected = paths ?? (await bridge.pickImportImages());
    const expanded = bridge.expandImportPaths ? await bridge.expandImportPaths(selected) : {paths:selected,errors:[]};
    const files = expanded.paths;
    const failures: string[] = [...expanded.errors];
    const conversions: string[] = [];
    let target = separateCanvases ? null : s.activeId;
    for (const path of files) {
      if (separateCanvases) target = null;
      try {
        if(/\.(mov|mp4)$/i.test(path)){
          const movie=await openMovie(bridge,path);
          try {
            const doc=target?useEditor.getState().documents[target]:null;
            const used=doc?.layers.reduce((total,l)=>total+l.pixelsWidth*l.pixelsHeight,0)??0;
            if(movie.videoWidth*movie.videoHeight>100_000_000-used)throw Error("The movie exceeds the project's pixel budget");
            const frame=framePixels(movie);
            const id=engine.importMovie(target,frame,bridge.baseName(path),{bookmark:"",windowsPath:path,duration:movie.duration,seconds:0},at??null);
            if(!target){target=id; useEditor.getState().openDocument(id);}else useEditor.getState().refresh(id);
          } finally {movie.dispose();}
          continue;
        }
        if(/\.(pdf|heic|heif|hif)$/i.test(path)){
          if(!bridge.decodeNativeImage)throw new Error("This image format requires the Windows native decoder");
          const doc=target?useEditor.getState().documents[target]:null;
          const used=doc?.layers.reduce((n,l)=>n+l.pixelsWidth*l.pixelsHeight,0)??0;
          const decoded=await bridge.decodeNativeImage(path,doc?[doc.width,doc.height]:null,Math.max(0,100_000_000-used));
          const id=engine.importPages(target,decoded,target?at??null:null);
          if(!target){target=id;useEditor.getState().openDocument(id);}else{useEditor.getState().refresh(id);useEditor.getState().revealActiveLayer();}
          continue;
        }
        if(bridge.importCmykFile)await initializeColorProfiles(bridge);
        const converted=/\.(psd|psb|jpg|jpeg|tif|tiff)$/i.test(path)&&bridge.importCmykFile?await bridge.importCmykFile(path,useColorProof.getState().profile?.path??null):null;
        const raw=isCameraRaw(path)?await developCameraRaw(path,bridge):null;
        if(isCameraRaw(path)&&!raw)continue;
        const bytes = converted?new Uint8Array():raw?raw.bytes:await bridge.readFile(path);
        if(!bytes)continue;
        const photoshop=bytes.length>=4&&bytes[0]===56&&bytes[1]===66&&bytes[2]===80&&bytes[3]===83;
        const imported=converted?engine.importPhotoshopPackage(target,converted,target?at??null:null):photoshop?engine.importPhotoshopProjects(target,bytes,target?at??null:null):null;
        if(converted)void chooseColorProfile(bridge,converted.profile.path);
        if(imported)conversions.push(...imported.conversions.map(c=>`${bridge.baseName(path)} / ${c.layerName}: ${c.message}`));
        if(imported?.artboards){
          for(const project of imported.projects){useEditor.getState().openDocument(project.id);useEditor.setState(s=>({untitledNames:{...s.untitledNames,[project.id]:project.name}}));}
          continue;
        }
        const id = imported?.projects[0].id ?? engine.importImage(target, bytes, bridge.baseName(path), target ? at ?? null : null);
        if(raw?.openCameraRaw){const layer=engine.state(id).activeLayerId;if(layer)cameraRawAfter={doc:id,layer};}
        // Import does not go through `store.run`, so the reveal has to be called here: an
        // import with a folder active lands inside it (`import_raster` sets parent_id), and a
        // collapsed folder would otherwise leave the new layer active with no row.
        if (!target) { target = id; useEditor.getState().openDocument(id); }
        else {
          useEditor.getState().refresh(id);
          // Only for the document on screen, for the same reason `refresh` reconciles only
          // that one: a background import must not reopen folders the user collapsed here.
          if (id === useEditor.getState().activeId) useEditor.getState().revealActiveLayer();
        }
      } catch (e) { failures.push(`${bridge.baseName(path)}: ${e instanceof Error ? e.message : String(e)}`); }
    }
    if(conversions.length)await showImportConversions(conversions);
    if (failures.length) throw new Error(failures.join("\n"));
  });
  const request=cameraRawAfter as {doc:string;layer:string}|null;
  if(request){const s=useEditor.getState();if(s.documents[request.doc]?.layers.some(l=>l.id===request.layer)){s.setActive(request.doc);s.selectLayers([request.layer],request.layer);s.beginAdjust({kind:"CameraRaw"});}}
}

export function layerExportNames(names: string[]): string[] {
  const used = new Set<string>();
  return names.map(raw => {
    let base = raw.replace(/[\\/:*?"<>|\u0000-\u001f]/g, "-").trim().replace(/[ .]+$/g, "");
    if (!base || base.startsWith(".") || /^(con|prn|aux|nul|(?:lpt|com)[1-9])(?:\.|$)/i.test(base)) base = "Layer" + base;
    // Keep room for the numeric suffix and PNG extension within a Windows filename component.
    base = Array.from(base).reduce((s,c) => s.length+c.length <= 230 ? s+c : s,"");
    let unique = base, index = 2;
    while (used.has(unique.toLowerCase())) unique = base + " " + index++;
    used.add(unique.toLowerCase());
    return unique + ".png";
  });
}

export async function exportSelectedLayers(): Promise<void> {
  await guarded(async () => {
    const {s, engine, bridge} = ctx();
    const doc = s.activeId ? s.documents[s.activeId] : null;
    if (!doc) return;
    const selected = new Set(s.selectedLayerIds.length ? s.selectedLayerIds : [doc.activeLayerId]);
    const layers = [...doc.layers].reverse().filter(l => selected.has(l.id));
    if (!layers.length) return;
    const names = layerExportNames(layers.map(l => l.name));
    let paths: string[];
    if (layers.length === 1) {
      const path = await bridge.pickExportFile(names[0].slice(0,-4), "png");
      if (!path) return;
      paths = [path];
    } else {
      if (!bridge.pickExportFolder || !bridge.existingFiles) throw new Error("Folder export is unavailable in this window.");
      const folder = await bridge.pickExportFolder();
      if (!folder) return;
      paths = names.map(name => folder.replace(/[\\/]+$/,"") + "/" + name);
      const existing = await bridge.existingFiles(paths);
      if (existing.length && !window.confirm("Replace " + existing.length + " existing PNG file(s) in this folder?")) return;
    }
    const skipped: string[] = [];
    for (const [index, layer] of layers.entries()) {
      const png = engine.exportLayerPng(doc.id, layer.id);
      if (png?.length) await bridge.writeFile(paths[index], png);
      else skipped.push(layer.name);
    }
    if (skipped.length) s.setError("No visible pixels to export in " + skipped.join(", ") + ".");
  });
}

export async function exportPng(): Promise<void> {
  await guarded(async () => {
    const { s, engine, bridge } = ctx();
    const doc = s.activeId ? s.documents[s.activeId] : null;
    if (!doc) return;
    const path = await bridge.pickExportFile(doc.path ? bridge.baseName(doc.path) : "Untitled", "png");
    if (!path) return;
    await bridge.writeFile(path, engine.exportPng(doc.id));
  });
}

/** Returns false when the user cancelled. Closes `id` whether or not it is on screen: closing a
 * background tab must not switch to it first, which would cancel the active document's panel. */
export async function closeProject(id: string): Promise<boolean> {
  const { s } = ctx();
  if (!s.documents[id]) return true;
  if (s.sheet) return false;
  let closed = false;
  await guarded(async () => {
    const current = useEditor.getState();
    const doc = current.documents[id];
    const activeDraft = current.activeId === id && (current.transformEdit || current.gradientEdit || current.panelOwnsDocument());
    if (doc.isModified || activeDraft) {
      const choice = await chooseProjectClose(doc.path ? s.bridge!.baseName(doc.path) : s.untitledNames[id] ?? "Untitled");
      if (choice === "cancel") return;
      if (choice === "save") {
        const state = useEditor.getState();
        if (state.activeId === id) {
          if (state.panelOwnsDocument(true)) return;
          state.commitTransform();
          state.commitGradient();
          if (useEditor.getState().working) { useEditor.getState().setError(BUSY_MESSAGE); return; }
        }
        await saveFlow(id);
        // Cancelling Save As or a failed write must never silently discard changes.
        if (useEditor.getState().documents[id]?.isModified) return;
      }
    }
    useEditor.getState().closeDocument(id);
    closed = true;
  });
  return closed;
}

/** Returns false when the user cancelled. */
export async function closeActive(): Promise<boolean> {
  const id = useEditor.getState().activeId;
  return id ? closeProject(id) : true;
}

export async function importFolder():Promise<void>{
  const s=useEditor.getState();if(s.panelOwnsDocument()||s.working||s.busy||!s.bridge?.pickImportFolder)return;
  try{const path=await s.bridge.pickImportFolder();if(path)await importImages([path]);}catch(e){s.setError(e instanceof Error?e.message:String(e));}
}
