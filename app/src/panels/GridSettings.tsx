import {useEffect,useState} from "react";
import {grid,previewGrid,saveGrid,type LayoutGrid} from "../tools/layout-grid";
import {useEditor} from "../state/store";
import {NumberInput} from "./NumberInput";

export function GridSettings(){
  const [draft,set]=useState<LayoutGrid>(()=>({...grid(),visible:true}));
  const close=useEditor(s=>s.closeSheet),redraw=useEditor(s=>s.invalidate);
  useEffect(()=>{previewGrid(draft);redraw();return()=>{previewGrid(null);redraw();};},[draft,redraw]);
  const patch=(p:Partial<LayoutGrid>)=>set(g=>({...g,...p}));
  const save=()=>{saveGrid(draft);close();};
  return <section className="adjust-panel" role="dialog" aria-label="Grid Settings" onKeyDown={e=>{if(e.key==="Escape")close();}}>
    <div className="adjust-header">Grid Settings</div>
    <div className="adjust-body">
      <label>Gridline every (px)<NumberInput label="Grid spacing" value={draft.spacing} min={2} max={4096} onChange={spacing=>patch({spacing,subdivisions:Math.min(spacing,draft.subdivisions)})}/></label>
      <label>Subdivisions<NumberInput label="Grid subdivisions" min={1} max={Math.min(64,draft.spacing)} value={draft.subdivisions} onChange={subdivisions=>patch({subdivisions})}/></label>
      <label>Color<input type="color" value={draft.color} onChange={e=>patch({color:e.target.value})}/></label>
      <label>Style<select value={draft.style} onChange={e=>patch({style:e.target.value as LayoutGrid["style"]})}>{["Lines","Dashed","Dots"].map(v=><option key={v}>{v}</option>)}</select></label>
      <label>Opacity<input type="range" min={0} max={100} value={draft.opacity} onChange={e=>patch({opacity:Number(e.target.value)})}/>{draft.opacity}%</label>
    </div><div className="adjust-footer"><button onClick={close}>Cancel</button><button className="primary" onClick={save}>Apply</button></div>
  </section>;
}
