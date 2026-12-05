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
  /**
   * Repackage what's playing for the TV, from where it is now. Resolves to
   * a note when the subtitles can't go along.
   */
  prepare: () => invoke<string | null>("airplay_prepare"),
  /** Remake the TV's stream from `position` after the subtitles changed. */
  resubtitle: (position: number) => invoke<string | null>("airplay_resubtitle", { position }),
};

/** Whether a repackaged stream is being made or waiting for a TV. */
export type Prep = "idle" | "preparing" | "ready";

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

/**
 * Why this source can't AirPlay at all, or `null`. Links that need request
 * headers can: Marquee repackages them, sending the headers itself.
 */
export function shareBlock(item: StreamItem): string | null {
  if (item.kind.kind === "torrent" || item.kind.kind === "playable") return null;
  return "AirPlay isn't available for this kind of source.";
}

/**
 * Whether the TV could fetch the source itself: a plain http(s) link with
 * no extra headers, or a torrent (shared on the home network).
 */
export function isShareable(item: StreamItem): boolean {
  if (item.kind.kind === "torrent") return true;
  if (item.kind.kind !== "playable") return false;
  const headers = item.stream.behaviorHints?.proxyHeaders?.request ?? {};
  return Object.keys(headers).length === 0;
}

/**
 * How what's loaded can reach a TV, judged from what mpv found:
 * - `direct`: the TV plays the source itself (MP4/MOV or HLS, H.264 or
 *   HEVC, AAC or Dolby audio, a link it can fetch).
 * - `prepare`: Marquee repackages it first (MKV, other audio, or a link
 *   needing headers). The video is copied as it is, so it must be H.264
 *   or HEVC.
 * - `none`: it can't, with the reason.
 */
export type AirplayMode = { mode: "direct" | "prepare" | "none"; reason: string };

const NATIVE_AUDIO = ["aac", "ac3", "eac3", "mp3", "alac"];
/** Subtitle formats that become WebVTT for the TV (mirrors `is_text_subtitle`). */
const TEXT_SUBS = ["subrip", "srt", "ass", "ssa", "webvtt", "mov_text", "text", "microdvd", "subviewer", "eia_608"];

/** Whether the subtitles on screen can be shown on the TV too. */
export function textSubtitlesOn(state: PlayerState): boolean {
  const t = state.tracks.find((t) => t.kind === "sub" && t.selected);
  if (!t) return false;
  return t.codec ? TEXT_SUBS.includes(t.codec) : t.external;
}

export function airplayable(state: PlayerState, shareable: boolean, block?: string | null): AirplayMode {
  if (block) return { mode: "none", reason: block };
  if (!state.loaded) return { mode: "none", reason: "Loading…" };
  if (state.videoFormat && !["h264", "hevc"].includes(state.videoFormat)) {
    return { mode: "none", reason: `TVs can't play ${state.videoFormat.toUpperCase()} video over AirPlay.` };
  }
  const container = state.fileFormat ?? "";
  const nativeContainer = /mp4|mov|hls/.test(container);
  const nativeAudio = !state.audioCodec || NATIVE_AUDIO.includes(state.audioCodec);
  // Subtitles travel inside the repackaged stream; the TV can't draw mpv's.
  const subs = textSubtitlesOn(state);
  if (shareable && nativeContainer && nativeAudio && !subs) return { mode: "direct", reason: "AirPlay" };
  const what = !nativeContainer
    ? `${container.includes("matroska") ? "MKV" : container.toUpperCase() || "This"} files need`
    : !nativeAudio
      ? `${state.audioCodec!.toUpperCase()} audio needs`
      : subs
        ? "Subtitles need"
        : "This link needs";
  return { mode: "prepare", reason: `AirPlay: ${what} preparing for your TV first` };
}
