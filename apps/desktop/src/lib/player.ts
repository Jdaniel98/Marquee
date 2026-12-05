import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useEffect, useState } from "react";

/** Mirrors `mpv_host::PlayerState`. Times are in seconds. */
export interface PlayerState {
  loaded: boolean;
  paused: boolean;
  buffering: boolean;
  ended: boolean;
  position: number | null;
  duration: number | null;
  cacheAhead: number | null;
  volume: number | null;
  muted: boolean;
  speed: number | null;
  width: number | null;
  height: number | null;
  videoFps: number | null;
  renderFps: number | null;
  droppedFrames: number | null;
  decoderDroppedFrames: number | null;
  hwdec: string | null;
  videoCodec: string | null;
  gamma: string | null;
  primaries: string | null;
  error: string | null;
}

export interface SpikeInfo {
  mode: "embedded" | "wid" | "window";
  platform: string;
  mpvVersion: string | null;
  ready: boolean;
}

/** Mirrors `addon_client::MetaPreview`. */
export interface MetaPreview {
  id: string;
  type: string;
  name: string;
  poster?: string | null;
  background?: string | null;
  description?: string | null;
  releaseInfo?: string | null;
  imdbRating?: string | null;
  genres?: string[];
}

export const EMPTY_STATE: PlayerState = {
  loaded: false,
  paused: false,
  buffering: false,
  ended: false,
  position: null,
  duration: null,
  cacheAhead: null,
  volume: null,
  muted: false,
  speed: null,
  width: null,
  height: null,
  videoFps: null,
  renderFps: null,
  droppedFrames: null,
  decoderDroppedFrames: null,
  hwdec: null,
  videoCodec: null,
  gamma: null,
  primaries: null,
  error: null,
};

export const player = {
  load: (source: string) => invoke<void>("player_load", { source }),
  command: (name: string, ...args: (string | number)[]) =>
    invoke<void>("player_command", { name, args: args.map(String) }),
  set: (name: string, value: boolean | number | string) => invoke<void>("player_set", { name, value }),
  state: () => invoke<PlayerState>("player_state"),
  info: () => invoke<SpikeInfo>("spike_info"),

  togglePause: () => player.command("cycle", "pause"),
  seekBy: (secs: number) => player.command("seek", secs, "relative"),
  seekTo: (secs: number) => player.command("seek", secs, "absolute"),
  stop: () => player.command("stop"),
};

export const catalogTop = (kind: "movie" | "series") => invoke<MetaPreview[]>("catalog_top", { kind });

/** Live player state from the `player://state` event. */
export function usePlayerState(): PlayerState {
  const [state, setState] = useState<PlayerState>(EMPTY_STATE);
  useEffect(() => {
    let alive = true;
    player.state().then((s) => alive && setState(s)).catch(() => {});
    const unlisten = listen<PlayerState>("player://state", (e) => setState(e.payload));
    return () => {
      alive = false;
      unlisten.then((f) => f());
    };
  }, []);
  return state;
}

export function formatTime(secs: number | null | undefined): string {
  if (secs == null || !Number.isFinite(secs)) return "--:--";
  const s = Math.max(0, Math.floor(secs));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const ss = String(s % 60).padStart(2, "0");
  return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${ss}` : `${m}:${ss}`;
}
