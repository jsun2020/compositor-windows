import type { ShellBridge } from "../shell/bridge";

export type MoviePlayer = HTMLVideoElement & { dispose(): void };

function mediaEvent(video: HTMLVideoElement, name: string, start: () => void): Promise<void> {
  return new Promise((resolve, reject) => {
    const finish = (failure?: Error) => {
      clearTimeout(timer);
      video.removeEventListener(name, ready);
      video.removeEventListener("error", error);
      video.removeEventListener("abort", abort);
      if (failure) reject(failure); else resolve();
    };
    const ready = () => finish();
    const error = () => finish(Error(video.error?.message || "Windows cannot decode this video track."));
    const abort = () => finish(Error("Video loading was interrupted."));
    const timer = window.setTimeout(() => finish(Error("Timed out reading the linked video.")), 15000);
    video.addEventListener(name, ready);
    video.addEventListener("error", error);
    video.addEventListener("abort", abort);
    start();
  });
}

export async function openMovie(bridge: ShellBridge, path: string): Promise<MoviePlayer> {
  const url = await bridge.movieUrl(path);
  const video = document.createElement("video") as MoviePlayer;
  video.preload = "auto";
  video.crossOrigin = "anonymous";
  video.playsInline = true;
  video.muted = true;
  video.dispose = () => {
    video.pause();
    video.removeAttribute("src");
    video.load();
    if (url.startsWith("blob:")) URL.revokeObjectURL(url);
  };
  try {
    await mediaEvent(video, "loadeddata", () => { video.src = url; });
    if (!Number.isFinite(video.duration) || video.duration <= 0 || !video.videoWidth || !video.videoHeight ||
        Math.max(video.videoWidth, video.videoHeight) > 30000 || video.videoWidth * video.videoHeight > 100_000_000)
      throw Error("The movie has no supported video track or exceeds the image size limit.");
    return video;
  } catch (error) { video.dispose(); throw error; }
}

export async function seekMovie(video: MoviePlayer, time: number) {
  const at = Math.max(0, Math.min(video.duration - Math.min(0.001, video.duration / 2), time));
  if (Math.abs(video.currentTime - at) < 0.0001 && !video.seeking) return;
  await mediaEvent(video, "seeked", () => { video.currentTime = at; });
}

const surfaces = new WeakMap<HTMLVideoElement, HTMLCanvasElement>();
export function framePixels(video: HTMLVideoElement, maxSide = Infinity): ImageData {
  const ratio = Math.min(1, maxSide / Math.max(video.videoWidth, video.videoHeight));
  const width = Math.max(1, Math.round(video.videoWidth * ratio));
  const height = Math.max(1, Math.round(video.videoHeight * ratio));
  const canvas = surfaces.get(video) ?? document.createElement("canvas");
  surfaces.set(video, canvas);
  if (canvas.width !== width) canvas.width = width;
  if (canvas.height !== height) canvas.height = height;
  // Use one sRGB conversion for playback, scrubbing and the saved frame, including HDR sources.
  const ctx = canvas.getContext("2d", { colorSpace: "srgb", willReadFrequently: true })!;
  ctx.drawImage(video, 0, 0, width, height);
  return ctx.getImageData(0, 0, width, height);
}
