import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useEffect, useState } from "react";
import type { StreamItem } from "./api";
import type { PlayerState } from "./player";

/** Mirrors `airplay::AirplayState`. */
export interface AirplayState {
  active: boolean;
  position: number | null;
  duration: number | null;
  paused: boolean;
}

const IDLE: AirplayState = { active: false, position: null, duration: null, paused: false };

export const airplay = {
  /** Put Apple's AirPlay button over `el`, or hide it. */
  place: (el: Element | null) => {
    const r = el?.getBoundingClientRect();
    const rect = r && r.width > 0 ? { x: r.left, y: r.top, w: r.width, h: r.height } : null;
    return invoke<void>("airplay_place", { rect }).catch(() => {});
  },
  play: () => invoke<void>("airplay_control", { action: "play", position: null }),
  pause: () => invoke<void>("airplay_control", { action: "pause", position: null }),
  seek: (position: number) => invoke<void>("airplay_control", { action: "seek", position }),
  stop: () => invoke<void>("airplay_control", { action: "stop", position: null }),
};

export function useAirplayState(): AirplayState {
  const [state, setState] = useState<AirplayState>(IDLE);
  useEffect(() => {
    const off = listen<AirplayState>("airplay://state", (e) => setState(e.payload));
    return () => {
      off.then((f) => f()).catch(() => {});
    };
  }, []);
  return state;
}

/** A plain http(s) link with no extra headers: something a TV can fetch. */
export function isShareable(item: StreamItem): boolean {
  if (item.kind.kind !== "playable") return false;
  const headers = item.stream.behaviorHints?.proxyHeaders?.request ?? {};
  return Object.keys(headers).length === 0;
}

/**
 * Whether the TV could play what's loaded, judged from what mpv found:
 * MP4/MOV or HLS, H.264 or HEVC, AAC or Dolby audio.
 */
export function airplayable(state: PlayerState, shareable: boolean): { ok: boolean; reason: string } {
  if (!shareable) return { ok: false, reason: "AirPlay isn't available for this source (torrent or protected link)." };
  if (!state.loaded) return { ok: false, reason: "Loading…" };
  const container = state.fileFormat ?? "";
  if (!/mp4|mov|hls/.test(container)) {
    const name = container.includes("matroska") ? "MKV" : container.toUpperCase() || "this format";
    return { ok: false, reason: `TVs can't play ${name} files over AirPlay. Choose an MP4 source.` };
  }
  if (state.videoFormat && !["h264", "hevc"].includes(state.videoFormat)) {
    return { ok: false, reason: `TVs can't play ${state.videoFormat.toUpperCase()} video over AirPlay.` };
  }
  if (state.audioCodec && !["aac", "ac3", "eac3", "mp3", "alac"].includes(state.audioCodec)) {
    return { ok: false, reason: `TVs can't play ${state.audioCodec.toUpperCase()} audio over AirPlay.` };
  }
  return { ok: true, reason: "AirPlay" };
}
