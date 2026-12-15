import {useEditor,type Tool} from "../state/store";
import {ADJUSTMENT_KINDS,type Command,type PointTuple,type LayerTransform,type BlendMode} from "../engine/types";
import {BLEND_MODES} from "./layers";
import {newCanvas,openProject,saveProject,importImages} from "./files";
import {commandMenus} from "../panels/MenuBar";
import {DEFAULT_TEXT} from "../tools/text-style";

type Args = Record<string,unknown>;
const text = (value:unknown) => ({content:[{type:"text",text:JSON.stringify(value)}]});
function number(a:Args,key:string) {
  const n=a[key]; if(typeof n!=="number" || !Number.isFinite(n)) throw Error("Expected a number for "+key);
  return n;
}
function rgb(value:unknown):[number,number,number] {
  const m=/^#?([\da-f]{6})$/i.exec(String(value));
  if(!m)throw Error("Use a six-digit RGB hex color.");
  return [0,2,4].map(i=>parseInt(m[1].slice(i,i+2),16)/255) as [number,number,number];
}
function localPath(value:unknown,ext?:string) {
  if(typeof value!=="string" || !/^[A-Za-z]:[\\/]/.test(value) || /[:*?"<>|\x00-\x1f]/.test(value.slice(2)) ||
     value.slice(3).split(/[\\/]/).some(p=>!p || /[ .]$/.test(p) || /^(con|prn|aux|nul|com\d|lpt\d)(\.|$)/i.test(p)) ||
     (ext && !value.toLowerCase().endsWith(ext))) throw Error("Choose an absolute local Windows path"+(ext?" ending in "+ext:"")+".");
  return value;
}
function projectInfo(id:string) {
  const s=useEditor.getState(), d=s.documents[id];
  return {id,title:d.path ? s.bridge!.baseName(d.path) : s.untitledNames[id],modified:d.isModified,
    active_project_id:s.activeId,active_layer_id:d.activeLayerId,canvas:{width:d.width,height:d.height,resolution:d.resolution},
    adjustment_kinds:ADJUSTMENT_KINDS,blend_modes:BLEND_MODES,
    gif_frame_count:d.layers.find(l=>l.id===d.activeLayerId)?.gif?.frames.length??0,
    layers:d.layers.map(l=>({id:l.id,name:l.name,parent_id:l.parentId,visible:l.visible,is_group:l.isGroup,opacity:l.opacity,
      blend_mode:l.blendMode,has_mask:l.hasMask,has_pixels:l.hasPixels,adjustment:l.adjustment??null,text_style:l.text??null,shape_style:l.shape??null,
      movie:l.movie ? {seconds:l.movie.seconds,duration:l.movie.duration}:null,
      transform:{x:l.transform.origin[0],y:l.transform.origin[1],width:l.transform.size[0],height:l.transform.size[1],rotation:l.transform.rotation,flip_x:l.transform.flipX,flip_y:l.transform.flipY}}))};
}
const editorTools:Tool[]=["move","hand","zoom","crop","marquee","lasso","wand","eyedropper","gradient","shape","brush","eraser","blur","clone","healing","text"];
function commands() {
  const s=useEditor.getState();
  const menus=commandMenus(s).filter(m=>["Image","Layer","Select","Filter","View"].includes(m.title));
  return [...menus.flatMap(m=>m.items.flatMap(i=>i==="separator"?[]:[{id:i.id,name:i.label,menu:m.title,enabled:i.enabled!==false,run:i.run}])),
    ...editorTools.map(tool=>({id:"tool-"+tool,name:tool,menu:"Tools",enabled:true,run:()=>s.setTool(tool)}))];
}

export async function executeTool(name:string,a:Args) {
  const state=useEditor.getState, s=state(), engine=s.engine, bridge=s.bridge;
  if(!engine||!bridge)throw Error("Editor is starting.");
  const projects=()=>{const now=state();return {active_project_id:now.activeId,projects:now.order.map(id=>({id,name:now.documents[id].path??now.untitledNames[id],active:id===now.activeId}))};};
  if(name==="list_projects")return text(projects());
  if(s.sheet || s.busy || s.working || s.panelOwnsDocument() || s.brushDraft || s.transformEdit || s.gradientEdit || s.selectionDraft)
    throw Error("Finish the current edit or dialog before sending an editor command.");
  if(name==="new_project"){newCanvas(number(a,"width"),number(a,"height"));return text(projectInfo(state().activeId!));}
  if(name==="open_project"){
    const path=localPath(a.path,".comp");s.setError(null);await openProject(path);
    if(state().error)throw Error(state().error!);return text(projectInfo(state().activeId!));
  }
  const id=s.order.find(v=>v.toLowerCase()===String(a.project_id).toLowerCase());
  if(!id)throw Error("Unknown project ID.");
  if(name==="select_project"){s.setActive(id);return text(projectInfo(id));}
  if(id!==s.activeId)throw Error("The active project changed. Select the project before editing it.");
  const d=s.documents[id];
  const describe=()=>projectInfo(id);
  const target=d.layers.find(l=>l.id.toLowerCase()===String(a.layer_id??d.activeLayerId).toLowerCase());
  const layer=()=>{if(!target)throw Error("Layer not found.");return target;};
  const run=(cmd:Command)=>{if(!state().run(cmd))throw Error(state().error||"The edit was refused.");};
  switch(name) {
    case "get_project":return text(describe());
    case "list_commands":return text(commands().map(({run:_,...item})=>item));
    case "run_command":{
      const item=commands().find(c=>c.id===a.command_id);
      if(!item?.enabled)throw Error("Command is unavailable.");item.run();return text({invoked:item.id});
    }
    case "preview":{
      const scale=Math.min(1,960/Math.max(d.width,d.height));
      const png=engine.exportAs(id,{width:Math.max(1,Math.round(d.width*scale)),height:Math.max(1,Math.round(d.height*scale)),format:"PNG",quality:1,background:null});
      let binary="";for(let i=0;i<png.length;i+=8192) binary+=String.fromCharCode(...png.subarray(i,i+8192));
      return {content:[{type:"image",mimeType:"image/png",data:btoa(binary)}]};
    }
    case "import_media":s.setError(null);await importImages([localPath(a.path)]);if(state().error)throw Error(state().error!);break;
    case "save_project":if(!d.path)throw Error("Use save_project_copy to choose a new path.");s.setError(null);await saveProject();if(state().error)throw Error(state().error!);break;
    case "save_project_copy":await bridge.writePackage(localPath(a.path,".comp"),engine.savePackage(id),true);break;
    case "export_png":await bridge.writeFile(localPath(a.path,".png"),engine.exportPng(id),true);break;
    case "add_layer":{
      run({type:a.kind==="group"?"AddGroup":"AddBlankLayer"});
      if(typeof a.name==="string")run({type:"RenameLayer",id:state().documents[id].activeLayerId!,name:a.name});break;
    }
    case "add_text":{
      const [red,green,blue]=rgb(a.color), jobs=s.jobs;
      if(!jobs)throw Error("Text renderer unavailable.");
      const style={...DEFAULT_TEXT,content:String(a.text),fontName:String(a.font??DEFAULT_TEXT.fontName),fontSize:number(a,"font_size"),red,green,blue};
      const revision=d.undoEntryId;
      const result=await jobs.run("mcp-text-"+id,{kind:"text",input:JSON.stringify(style),pixels:null,mask:null});
      if(!result?.pixels||!result.header)throw Error("Text could not be rendered.");
      const now=state();if(now.activeId!==id || now.documents[id]?.undoEntryId!==revision || now.panelOwnsDocument() || now.busy || now.working || now.sheet)throw Error("The editor changed during text rendering.");
      const {width,height}=JSON.parse(result.header);
      engine.installText(id,null,style,width,height,result.pixels,[number(a,"x"),number(a,"y")],null);now.refresh(id);break;
    }
    case "add_shape":{
      const rect={x:number(a,"x"),y:number(a,"y"),width:number(a,"width"),height:number(a,"height")};
      run({type:"AddShape",shape:a.kind==="ellipse"?{kind:"Ellipse",rect}:{kind:"Rectangle",rect,cornerRadius:0},color:rgb(a.color)});break;
    }
    case "select_layer":s.selectLayers([layer().id],layer().id);break;
    case "edit_layer":{
      const l=layer(),patch:Extract<Command,{type:"EditLayer"}>={type:"EditLayer",id:l.id};
      if(typeof a.name==="string")patch.name=a.name;
      if(typeof a.visible==="boolean")patch.visible=a.visible;
      if(typeof a.opacity==="number")patch.opacity=a.opacity;
      if(a.blend_mode!==undefined){if(!BLEND_MODES.includes(a.blend_mode as BlendMode))throw Error("Unknown blend mode.");patch.mode=a.blend_mode as BlendMode;}
      if(a.transform){
        const t=a.transform as Args, old=l.transform, n=(k:string,f:number)=>t[k]===undefined?f:number(t,k);
        const tf:LayerTransform={...old,origin:[n("x",old.origin[0]),n("y",old.origin[1])],size:[n("width",old.size[0]),n("height",old.size[1])],rotation:n("rotation",old.rotation),flipX:typeof t.flip_x==="boolean"?t.flip_x:old.flipX,flipY:typeof t.flip_y==="boolean"?t.flip_y:old.flipY};
        patch.transform=tf;
      }
      run(patch);break;
    }
    case "duplicate_layer":run({type:"DuplicateLayer",id:layer().id});break;
    case "move_layer":run({type:"MoveLayerBy",id:layer().id,offset:a.direction==="up"?1:-1});break;
    case "delete_layer":run({type:"DeleteLayer",id:layer().id});break;
    case "add_adjustment":{
      const kind=ADJUSTMENT_KINDS.find(k=>k===a.kind);if(!kind)throw Error("Unknown adjustment.");
      run({type:"AddAdjustmentLayer",kind,seed:Math.floor(Math.random()*0xffffffff),shadows:null,highlights:null});break;
    }
    case "set_adjustment":{
      const l=layer();if(!l.adjustment)throw Error("Choose an adjustment layer.");
      const fields=a.settings as Args;
      if(!fields || Object.keys(fields).some(k=>!(Object.hasOwn(l.adjustment!,k)) || k==="kind"))throw Error("Unknown or immutable adjustment field.");
      run({type:"SetAdjustment",id:l.id,adjustment:{...l.adjustment,...fields}});break;
    }
    case "add_mask":run({type:d.selection?"AddMaskFromSelection":"AddMask",id:layer().id,revealing:a.reveal!==false});break;
    case "set_selection":{
      if(a.mode==="all" || a.mode==="none")run({type:a.mode==="all"?"SelectAll":"Deselect"});
      else {const x=number(a,"x"),y=number(a,"y"),w=number(a,"width"),h=number(a,"height");
        if(w<=0||h<=0)throw Error("Selection dimensions must be positive.");
        run({type:"SelectShape",kind:"Rectangle",points:[[x,y],[x+w,y],[x+w,y+h],[x,y+h]],mode:"Replace",antialiased:false});}break;
    }
    case "invert_pixels":run({type:"InvertPixels",id:layer().id,mask:s.maskTargeted()});break;
    case "brush_stroke":{
      if(layer().movie)throw Error("Grab a still frame before painting a linked movie through MCP.");
      const diameter=number(a,"diameter"),points=(a.points as Args[]).map(p=>[number(p,"x"),number(p,"y")] as PointTuple);
      if(points.some(([x,y])=>x < -diameter || y < -diameter || x>d.width+diameter || y>d.height+diameter))throw Error("Stroke is outside the canvas.");
      run({type:"BrushStroke",id:layer().id,mask:s.maskTargeted(),brush:{points,diameter,hardness:number(a,"hardness"),opacity:number(a,"opacity"),color:[...rgb(a.color),1],erasing:false}});break;
    }
    case "select_gif_frame":{
      const l=layer(),frame=l.gif?.frames[number(a,"frame")-1];if(!frame)throw Error("GIF frame not found.");run({type:"SelectGifFrame",id:l.id,index:frame.index});break;
    }
    case "set_gif_delay":{
      const l=layer();if(!l.gif)throw Error("Choose a GIF layer.");
      run({type:"EditGif",id:l.id,edit:{type:"Timing",timing:{...l.gif.timing,mode:a.milliseconds===null?"Frame delay":"Same for all",uniformDelay:a.milliseconds===null?l.gif.timing.uniformDelay:number(a,"milliseconds")/1000}}});break;
    }
    case "undo":if(!d.canUndo)throw Error("Nothing to undo.");s.undo();break;
    case "redo":if(!d.canRedo)throw Error("Nothing to redo.");s.redo();break;
    default:throw Error("Unknown editor tool.");
  }
  return text(describe());
}
