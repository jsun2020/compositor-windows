export interface LayoutGrid { visible:boolean; spacing:number; subdivisions:number; color:string; opacity:number; style:"Lines"|"Dashed"|"Dots" }
const key="compositor.layoutGrid";
const defaults:LayoutGrid={visible:false,spacing:64,subdivisions:8,color:"#a5a5a5",opacity:50,style:"Lines"};
function normalize(g:Partial<LayoutGrid>):LayoutGrid {
  const bound=(v:unknown,low:number,high:number,fallback:number)=>typeof v==="number" && Number.isFinite(v)?Math.min(high,Math.max(low,Math.round(v))):fallback;
  const spacing=bound(g.spacing,2,4096,64);
  return {visible:g.visible===true,spacing,subdivisions:bound(g.subdivisions,1,Math.min(64,spacing),Math.min(8,spacing)),
    color:typeof g.color==="string" && /^#[0-9a-f]{6}$/i.test(g.color)?g.color:defaults.color,
    opacity:bound(g.opacity,0,100,50),style:g.style==="Dashed"||g.style==="Dots"?g.style:"Lines"};
}
let stored:LayoutGrid;
try{stored=normalize(JSON.parse(localStorage.getItem(key)??"{}"));}catch{stored={...defaults};}
let draft:LayoutGrid|null=null;
export const grid=()=>draft??stored;
export function previewGrid(value:LayoutGrid|null){draft=value?normalize(value):null;}
export function saveGrid(value:LayoutGrid){stored=normalize(value);draft=null;localStorage.setItem(key,JSON.stringify(stored));}
export function drawGrid(ctx:CanvasRenderingContext2D, rect:{x:number;y:number;width:number;height:number}, scale:number, dpr:number) {
  const g=grid();if(!g.visible || scale<=0)return;
  const width=ctx.canvas.width/dpr,height=ctx.canvas.height/dpr;
  ctx.save();ctx.beginPath();ctx.rect(rect.x,rect.y,rect.width,rect.height);ctx.clip();
  ctx.strokeStyle=g.color;ctx.lineWidth=1/dpr;
  for(const major of [false,true]){
    const interval=g.spacing/(major?1:g.subdivisions),step=interval*scale;
    if(step*dpr<3)continue;
    ctx.globalAlpha=g.opacity/100*(major?1:.46);
    ctx.setLineDash(!major || g.style==="Dots"?[1,3]:g.style==="Dashed"?[5,4]:[]);
    ctx.beginPath();
    for(let i=Math.max(0,Math.ceil(-rect.x/step));i*step<=Math.min(rect.width,width-rect.x);i++){
      const x=rect.x+Math.round(i*interval)*scale;ctx.moveTo(x,Math.max(0,rect.y));ctx.lineTo(x,Math.min(height,rect.y+rect.height));
    }
    for(let i=Math.max(0,Math.ceil(-rect.y/step));i*step<=Math.min(rect.height,height-rect.y);i++){
      const y=rect.y+Math.round(i*interval)*scale;ctx.moveTo(Math.max(0,rect.x),y);ctx.lineTo(Math.min(width,rect.x+rect.width),y);
    }
    ctx.stroke();
  }
  ctx.restore();
}
