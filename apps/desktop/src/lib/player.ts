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
  /** Download speed in bytes per second. */
  netSpeed: number | null;
  /** Video bitrate in bits per second. */
  videoBitrate: number | null;
  volume: number | null;
  muted: boolean;
  speed: number | null;
  width: number | null;
  height: number | null;
  videoFps: number | null;
  renderFps: number | null;
  droppedFrames: number | null;
  decoderDroppedFrames: number | null;
  quality: string;
  hwdec: string | null;
  videoCodec: string | null;
  /** Short names: `h264`, `aac`, `mov,mp4,m4a,3gp,3g2,mj2`, `hls`, `matroska,webm`. */
  videoFormat: string | null;
  audioCodec: string | null;
  fileFormat: string | null;
  gamma: string | null;
  primaries: string | null;
  tracks: Track[];
  subDelay: number | null;
  error: string | null;
}

/** Mirrors `mpv_host::Track`: one audio or subtitle track of the file. */
export interface Track {
  id: number;
  kind: "audio" | "sub" | null;
  title: string | null;
  lang: string | null;
  codec: string | null;
  default: boolean;
  forced: boolean;
  external: boolean;
  selected: boolean;
  source: string | null;
  channels: number | null;
  hearingImpaired: boolean;
}

export interface SpikeInfo {
  mode: "embedded" | "wid" | "window";
  platform: string;
  mpvVersion: string | null;
  ready: boolean;
  retina: boolean;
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
  netSpeed: null,
  videoBitrate: null,
  volume: null,
  muted: false,
  speed: null,
  width: null,
  height: null,
  videoFps: null,
  renderFps: null,
  droppedFrames: null,
  decoderDroppedFrames: null,
  quality: "default",
  hwdec: null,
  videoCodec: null,
  videoFormat: null,
  audioCodec: null,
  fileFormat: null,
  gamma: null,
  primaries: null,
  tracks: [],
  subDelay: null,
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

/** Live player state from the `player://state` event. */
export function usePlayerState(): PlayerState {
  const [state, setState] = useState<PlayerState>(EMPTY_STATE);
  useEffect(() => {
    let alive = true;
    player.state().then((s) => alive && s && setState(s)).catch(() => {});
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

/** Megabits per second, for comparing download speed with stream bitrate. */
export function mbps(bitsPerSecond: number | null | undefined): number | null {
  return bitsPerSecond == null || bitsPerSecond <= 0 ? null : bitsPerSecond / 1e6;
}

/**
 * True when the download is clearly slower than the video needs, so the
 * player will keep stopping to buffer. Needs a few seconds of measurement.
 */
export function tooSlow(s: PlayerState): boolean {
  const net = mbps(s.netSpeed == null ? null : s.netSpeed * 8);
  const need = mbps(s.videoBitrate);
  return net != null && need != null && net < need * 1.1;
}
