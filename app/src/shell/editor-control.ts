import {isTauri,invoke} from "@tauri-apps/api/core";
import {listen,type UnlistenFn} from "@tauri-apps/api/event";
import {executeTool} from "../actions/editor-tools";

const key="compositor.allowEditorControl";
export const controlEnabled=()=>localStorage.getItem(key)==="true";
let unlisten:UnlistenFn|undefined;
let queue=Promise.resolve();
export async function helperConfig() {
  if (!isTauri()) return "";
  return JSON.stringify({mcpServers:{compositor:{command:await invoke<string>("control_helper_path"),args:[]}}},null,2);
}
export async function setControlEnabled(enabled:boolean) {
  if (isTauri()) {
    if(enabled && !unlisten) {
      unlisten=await listen<string>("editor-control-request",({payload:ticket})=>{
        queue=queue.then(async()=>{
          const call=await invoke<{name:string;arguments:Record<string,unknown>}|null>("control_claim",{ticket});
          if(!call || !controlEnabled()) return;
          let result;
          try { result=await executeTool(call.name,call.arguments); }
          catch(e){result={isError:true,content:[{type:"text",text:e instanceof Error?e.message:String(e)}]};}
          await invoke("control_reply",{ticket,result});
        }).catch(e=>console.error("Editor control",e));
      });
    }
    try{await invoke("control_enable",{enabled});}
    catch(e){if(enabled){unlisten?.();unlisten=undefined;}throw e;}
    if(!enabled){unlisten?.();unlisten=undefined;}
  }
  localStorage.setItem(key,String(enabled));
}
export async function initializeControl() { if(controlEnabled()) await setControlEnabled(true); }
