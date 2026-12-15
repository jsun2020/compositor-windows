import {expect,test} from "@playwright/test";
import {readFileSync} from "node:fs";
import {clickMenu} from "./helpers";

test("linked movie scrubs to a different frame, saves a poster and grabs an independent still",async({page})=>{
  await page.goto("/");await expect(page.getByTestId("engine-ready")).toBeVisible();
  const bytes=[...readFileSync("app/tests/fixtures/movies/red-blue.mp4")];
  await page.evaluate(b=>{const api=(window as any).__compositor;api.bridge.seedFile("C:/media/colors.mp4",new Uint8Array(b));api.bridge.setNextPick("C:/media/colors.mp4");},bytes);
  await clickMenu(page,"File","import");
  const transport=page.getByRole("region",{name:"Linked movie"});
  await expect(transport).toBeVisible();
  const poster=()=>page.evaluate(()=>{const a=(window as any).__compositor,s=a.store.getState();return Array.from(a.engine.exportPng(s.activeId));});
  const red=await poster();
  await page.getByRole("button",{name:"Last movie frame"}).click();
  await expect.poll(poster).not.toEqual(red);
  const blue=await poster();
  const movie=await page.evaluate(()=>{const a=(window as any).__compositor,s=a.store.getState(),p=a.engine.savePackage(s.activeId);const m=JSON.parse(p.manifest);
    const reopened=a.engine.openPackage(p,"C:/projects/poster.comp");s.openDocument(reopened);
    return {version:m.version,media:m.layers.find((l:any)=>l.movie)?.movie,assets:p.images.map((i:any)=>i.name)};});
  expect(movie.version).toBe(23);expect(movie.media.windowsPath).toBe("C:/media/colors.mp4");expect(movie.media.seconds).toBeGreaterThan(.7);
  expect(movie.assets.some((n:string)=>n.endsWith(".mp4"))).toBe(false);expect(await poster()).toEqual(blue);
  await page.getByRole("button",{name:"Grab frame"}).click();
  await expect(transport).toHaveCount(0);
  const layers=await page.evaluate(()=>{const s=(window as any).__compositor.store.getState();return s.documents[s.activeId].layers.map((l:any)=>!!l.movie);});
  expect(layers).toContain(true);expect(layers.at(-1)).toBe(false);
  const replacement=[...readFileSync("app/tests/fixtures/movies/replacement.mp4")];
  await page.evaluate(b=>{const a=(window as any).__compositor,s=a.store.getState();s.undo();
    a.bridge.seedFile("C:/media/replacement.mp4",new Uint8Array(b));a.bridge.setNextPick("C:/media/replacement.mp4");},replacement);
  await page.getByRole("button",{name:"Locate movie…"}).click();
  await expect.poll(()=>page.evaluate(()=>{const s=(window as any).__compositor.store.getState(),d=s.documents[s.activeId];
    const l=d.layers.find((item:any)=>item.movie);return [l.pixelsWidth,l.pixelsHeight,l.transform.size,l.movie.seconds,l.movie.windowsPath];}))
    .toEqual([48,32,[64,48],0,"C:/media/replacement.mp4"]);
});

test("appearance follows the system, persists, and AI control is opt-in", async({page})=>{
  await page.goto("/");await expect(page.getByTestId("engine-ready")).toBeVisible();
  const surround = () => page.evaluate(()=>(window as any).__compositor.renderer.readPixels()[0]);
  await clickMenu(page,"File","settings");
  await expect(page.getByRole("checkbox",{name:/Allow local MCP/})).not.toBeChecked();
  await page.getByLabel("Appearance").selectOption("Auto");await page.emulateMedia({colorScheme:"light"});
  await expect(page.locator("html")).toHaveAttribute("data-appearance","Light");
  await expect.poll(surround).toBe(219);
  await page.emulateMedia({colorScheme:"dark"});await expect(page.locator("html")).toHaveAttribute("data-appearance","Dark");
  await expect.poll(surround).toBe(41);
  await page.getByLabel("Appearance").selectOption("Light");await page.reload();
  await expect(page.locator("html")).toHaveAttribute("data-appearance","Light");
});

test("local editor tools use one undo entry, guard the active tab and refuse overwrites",async({page})=>{
  await page.goto("/");await expect(page.getByTestId("engine-ready")).toBeVisible();
  const result=await page.evaluate(async()=>{
    const source="/src/actions/editor-tools.ts";const {executeTool:call}=await import(source);
    const a=(window as any).__compositor;
    const get=()=>{const s=a.store.getState();return s.documents[s.activeId];};
    await call("new_project",{width:20,height:12});const project_id=get().id;
    await call("add_shape",{project_id,kind:"rectangle",x:1,y:1,width:8,height:6,color:"#ee2200"});
    const layer_id=get().activeLayerId,depth=get().undoDepth;
    await call("edit_layer",{project_id,layer_id,name:"Foreground",opacity:.45,transform:{x:3}});
    const edited=get();await call("undo",{project_id});
    const undone=get().layers.find((l:any)=>l.id===layer_id);
    const path="C:/projects/client.comp";await call("save_project_copy",{project_id,path});
    let overwrite=false;try{await call("save_project_copy",{project_id,path});}catch{overwrite=true;}
    const preview=await call("preview",{project_id});
    await call("new_project",{width:4,height:6});
    let stale=false;try{await call("delete_layer",{project_id,layer_id});}catch{stale=true;}
    return {single:edited.undoDepth===depth+1,restored:undone.opacity===1&&undone.transform.origin[0]===1,overwrite,stale,png:preview.content[0].mimeType};
  });
  expect(result).toEqual({single:true,restored:true,overwrite:true,stale:true,png:"image/png"});
});
