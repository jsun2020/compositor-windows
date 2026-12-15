import {useEffect,useState} from "react";
import {Sheet} from "./Sheet";
import {useEditor} from "../state/store";
import {preference,setAppearance,type Appearance} from "../state/appearance";
import {controlEnabled,setControlEnabled,helperConfig} from "../shell/editor-control";

export function SettingsSheet() {
  const close=useEditor(s=>s.closeSheet);
  const [mode,setMode]=useState(preference);
  const [enabled,setEnabled]=useState(controlEnabled);
  const [config,setConfig]=useState("");
  const [client,setClient]=useState("Claude Desktop");
  const [copied,setCopied]=useState(false);
  const [changing,setChanging]=useState(false);
  const [error,setError]=useState("");
  useEffect(()=>{helperConfig().then(setConfig).catch(()=>{});},[]);
  const helper=config ? JSON.parse(config).mcpServers.compositor.command as string : "";
  const snippet=client==="Claude Code"
    ? "claude mcp add --scope user --transport stdio compositor -- '"+helper.replaceAll("'","''")+"'"
    : client==="Codex" ? "[mcp_servers.compositor]\ncommand = "+JSON.stringify(helper) : config;
  return <Sheet title="Settings" primary="Done" canConfirm dismissOnly fieldOwnsEnter onConfirm={close} onCancel={close}>
    <label>Appearance <select aria-label="Appearance" value={mode} onChange={e=>{const next=e.target.value as Appearance;setAppearance(next);setMode(next);}}>
      <option>Dark</option><option>Light</option><option>Auto</option></select></label>
    <h3>AI editor control</h3>
    <label><input type="checkbox" disabled={changing} checked={enabled} onChange={async e=>{const next=e.target.checked;setChanging(true);try {await setControlEnabled(next);setEnabled(next);setError("");}catch(err){setError(String(err));}finally{setChanging(false);}}}/>Allow local MCP clients to edit open projects</label>
    {enabled && <><p>Keep Compositor open. Add the helper below as a local stdio server in your AI client, then reconnect the client.</p>
      {config && <><label>AI client<select value={client} onChange={e=>{setClient(e.target.value);setCopied(false);}}>
        <option>Claude Desktop</option><option>Claude Code</option><option>Codex</option><option>Other stdio client</option>
      </select></label>
      <textarea aria-label="MCP client configuration" readOnly value={snippet} rows={client==="Claude Code"?2:6}/>
      <button onClick={async()=>{try{await navigator.clipboard.writeText(snippet);setCopied(true);}catch{setError("Select and copy the configuration above.");}}}>{copied?"Copied":"Copy setup"}</button></>}</>}
    {error && <p role="alert">{error}</p>}
  </Sheet>;
}
