import {useSyncExternalStore} from "react";

export type Appearance = "Dark" | "Light" | "Auto";
const key = "compositor.appearance";
const media = window.matchMedia?.("(prefers-color-scheme: light)");
export function preference():Appearance {
  const value = localStorage.getItem(key);
  return value === "Light" || value === "Auto" ? value : "Dark";
}
function resolved() { const mode = preference(); return mode === "Auto" ? (media?.matches ? "Light" : "Dark") : mode; }
function apply() { document.documentElement.dataset.appearance = resolved(); window.dispatchEvent(new Event("compositor-appearance")); }
export function setAppearance(value:Appearance) { localStorage.setItem(key,value); apply(); }
media?.addEventListener("change",apply);
window.addEventListener("storage",e=>{if(e.key===key)apply();});
apply();
function subscribe(fn:()=>void) { window.addEventListener("compositor-appearance",fn); return ()=>window.removeEventListener("compositor-appearance",fn); }
export function useAppearance() { return useSyncExternalStore(subscribe,resolved); }
