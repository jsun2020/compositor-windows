import {useEffect, useRef, useState} from "react";
import {useEditor} from "../state/store";
import type {MovieLink} from "../engine/types";
import {openMovie, framePixels, seekMovie, type MoviePlayer} from "../tools/movie";

export function MovieTimeline() {
  const doc = useEditor(s => s.activeId ? s.documents[s.activeId] : null);
  const layer = doc?.layers.find(l => l.id === doc.activeLayerId);
  return doc && layer?.movie ? <Transport key={doc.id + layer.id} doc={doc.id} layer={layer.id} link={layer.movie}/> : null;
}

function Transport({doc, layer, link}: {doc:string; layer:string; link:MovieLink}) {
  const player = useRef<MoviePlayer | null>(null);
  const generation = useRef(0);
  const raf = useRef(0);
  const preview = useRef(false);
  const alive = useRef(true);
  const serial = useRef(Promise.resolve());
  const dragging=useRef(false);
  const [muted,setMuted]=useState(true);
  const [playing, setPlaying] = useState(false);
  const [time, setTime] = useState(link.seconds);
  const disabled = useEditor(s => !!(s.working || s.busy || s.sheet || s.panelOwnsDocument()));
  const state = useEditor.getState;
  const current = () => {
    const s = state(), d = s.documents[doc];
    return alive.current && !s.busy && !s.working && !s.sheet && !s.panelOwnsDocument() && s.activeId === doc && d?.activeLayerId === layer && !!d.layers.find(l => l.id === layer)?.movie;
  };
  function show(v:MoviePlayer, path:string, commit:boolean, relink=false) {
    if (!current()) return;
    const s = state();
    s.engine!.movieFrame(doc,layer,framePixels(v,commit ? Infinity : 960),
      {...link,bookmark:relink?"":link.bookmark,windowsPath:path,duration:v.duration,seconds:v.currentTime},commit);
    preview.current = !commit;
    if (commit) s.refresh(doc); else s.invalidate();
    setTime(v.currentTime);
  }
  function stop() {
    generation.current++;
    cancelAnimationFrame(raf.current);
    player.current?.pause();
    setPlaying(false);
  }
  function discard() {
    if (preview.current) {
      const s = state();
      if (s.documents[doc] && !s.panelOwnsDocument()) {
        s.engine!.setPreview(doc,null);
        s.invalidate();
      }
      preview.current = false;
    }
  }
  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
      generation.current++;
      cancelAnimationFrame(raf.current);
      player.current?.dispose();
      player.current = null;
      discard();
    };
  },[]);
  useEffect(() => { setTime(link.seconds); },[link.seconds]);
  useEffect(() => { if (disabled) { stop(); discard(); } },[disabled]);
  function operate(mode:"seek"|"preview"|"play"|"locate", at:number) {
    stop();
    const ticket = generation.current;
    const live = () => generation.current === ticket && current();
    serial.current = serial.current.then(async () => {
      if (!live()) return;
      let path = link.windowsPath;
      if (mode === "locate") path = await state().bridge!.pickMovie() ?? undefined;
      if (!live() || (!path && mode === "locate")) return;
      if (!path) throw Error("Locate the source movie to play this layer. Its saved frame is available.");
      let video = player.current;
      if (!video || video.dataset.path !== path) {
        const opened = await openMovie(state().bridge!,path);
        if (!live()) { opened.dispose(); return; }
        video?.dispose();
        video = player.current = opened;
        video.dataset.path = path;
      }
      await seekMovie(video,mode==="locate"?0:at);
      if (!live()) return;
      if (mode !== "play") { show(video,path,mode!=="preview",mode==="locate"); return; }
      video.muted=muted;
      await video.play();
      if (!live()) { video.pause(); return; }
      setPlaying(true);
      const v = video, source = path;
      const tick = () => {
        if (!live() || document.hidden) { stop(); discard(); return; }
        try {
          show(v,source,v.ended);
          if (v.ended) stop(); else raf.current = requestAnimationFrame(tick);
        } catch (err) { stop(); discard(); state().setError(String(err)); }
      };
      tick();
    }).catch(err => { if (live()) { discard(); setTime(link.seconds); state().setError(String(err)); } });
  }
  // A paint stroke or save outside the transport must see the full-resolution displayed frame.
  useEffect(() => {
    if (!playing) return;
    const finish = (e:Event) => {
      if (e.target instanceof Element && e.target.closest(".movie-timeline")) return;
      const v = player.current;
      stop();
      if (v && current() && v.dataset.path) show(v,v.dataset.path,true);
    };
    document.addEventListener("pointerdown",finish,true);
    document.addEventListener("keydown",finish,true);
    return () => { document.removeEventListener("pointerdown",finish,true); document.removeEventListener("keydown",finish,true); };
  },[playing]);
  return <section className="gif-timeline movie-timeline" aria-label="Linked movie">
    <div className="gif-controls">
      <button disabled={disabled} onClick={()=>operate("seek",0)} aria-label="First movie frame">|◀</button>
      <button disabled={disabled} onClick={()=>operate(playing ? "seek" : "play", !playing && time >= link.duration-.002 ? 0 : time)}>{playing ? "Pause movie" : "Play movie"}</button>
      <button aria-label={muted?"Unmute movie":"Mute movie"} onClick={()=>{setMuted(!muted);if(player.current)player.current.muted=!muted;}}>{muted?"Unmute":"Mute"}</button>
      <input aria-label="Movie position" type="range" min={0} max={link.duration} step="any" value={time} disabled={disabled}
        onPointerDown={e=>{dragging.current=true;e.currentTarget.setPointerCapture(e.pointerId);}}
        onPointerUp={e=>{if(dragging.current){dragging.current=false;operate("seek",Number(e.currentTarget.value));}}}
        onPointerCancel={()=>{dragging.current=false;stop();discard();setTime(link.seconds);}}
        onChange={e=>{const at=Number(e.target.value);setTime(at);operate(dragging.current?"preview":"seek",at);}}/>
      <output>{time.toFixed(2)} / {link.duration.toFixed(2)} s</output>
      <button disabled={disabled} onClick={()=>operate("seek",link.duration)} aria-label="Last movie frame">▶|</button>
      <button disabled={disabled||playing} onClick={()=>state().run({type:"GrabMovieFrame",id:layer})}>Grab frame</button>
      <button disabled={disabled} onClick={()=>operate("locate",time)}>Locate movie…</button>
    </div>
  </section>;
}
