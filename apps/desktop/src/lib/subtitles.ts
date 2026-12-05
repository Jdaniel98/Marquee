import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api, type SubtitlePrefs, type SubtitleSource } from "./api";
import { baseLang, languageName } from "./languages";
import { player, type PlayerState, type Track } from "./player";
import type { NowPlaying } from "./upNext";

/** What the subtitle menu and shortcuts work with. */
export interface Subtitles {
  prefs: SubtitlePrefs | null;
  /** Subtitle tracks in the file, plus external ones not from the addon list. */
  fileTracks: Track[];
  audioTracks: Track[];
  addonSubs: SubtitleSource[];
  loadingAddonSubs: boolean;
  /** The addon subtitle being downloaded right now. */
  pendingUrl: string | null;
  activeTrack: Track | null;
  /** URL of the addon subtitle on screen, if that's what's showing. */
  activeUrl: string | null;
  delay: number;
  selectTrack: (id: number | null) => void;
  selectAddon: (s: SubtitleSource) => Promise<void>;
  selectAudio: (id: number) => void;
  /** C key: off if on, otherwise the last choice or the best match. Returns a toast. */
  toggle: () => Promise<string>;
  nudgeDelay: (delta: number) => string;
  resetDelay: () => void;
  savePrefs: (next: SubtitlePrefs) => void;
}

const sameUrl = (a: string | null | undefined, b: string | null | undefined) => {
  if (!a || !b) return false;
  try {
    return new URL(a).href === new URL(b).href;
  } catch {
    return a === b;
  }
};

export function addonLabel(s: SubtitleSource): string {
  return `${languageName(s.lang)} · ${s.addonName}`;
}

const CODECS: Record<string, string> = {
  // Image-based subtitles can't be restyled, which is worth knowing.
  hdmv_pgs_subtitle: "Image",
  dvd_subtitle: "Image",
  dvb_subtitle: "Image",
  eac3: "Dolby Digital+",
  ac3: "Dolby Digital",
  truehd: "Dolby TrueHD",
  dts: "DTS",
  aac: "AAC",
  opus: "Opus",
  flac: "FLAC",
  mp3: "MP3",
  vorbis: "Vorbis",
  pcm_s16le: "PCM",
  pcm_s24le: "PCM",
};

export function trackLabel(t: Track): { name: string; detail: string } {
  const name = t.lang ? languageName(t.lang) : t.title || `Track ${t.id}`;
  const bits: string[] = [];
  // The title only when it adds something: "English (SDH)" under English is just "SDH".
  if (t.title && t.lang) {
    const extra = t.title
      .replace(new RegExp(`^${name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}`, "i"), "")
      .replace(/^[\s([{-]+|[\s)\]}]+$/g, "")
      .trim();
    if (extra) bits.push(extra);
  }
  const has = (word: string) => bits.some((b) => b.toLowerCase().includes(word.toLowerCase()));
  if (t.forced && !has("forced")) bits.push("Forced");
  if (t.hearingImpaired && !has("sdh") && !has("cc")) bits.push("SDH");
  if (t.kind === "audio" && t.channels) bits.push(t.channels >= 6 ? `${t.channels - 1}.1` : t.channels === 2 ? "Stereo" : t.channels === 1 ? "Mono" : `${t.channels} ch`);
  const codec = t.codec ? CODECS[t.codec] : undefined;
  if (codec) bits.push(codec);
  return { name, detail: bits.join(" · ") };
}

export function useSubtitles({
  nowPlaying,
  state,
  fileKey,
}: {
  nowPlaying: NowPlaying | null;
  state: PlayerState;
  fileKey: string | null;
}): Subtitles {
  const [prefs, setPrefs] = useState<SubtitlePrefs | null>(null);
  const [addonSubs, setAddonSubs] = useState<SubtitleSource[]>([]);
  const [loadingAddonSubs, setLoading] = useState(false);
  const [pendingUrl, setPendingUrl] = useState<string | null>(null);
  const last = useRef<{ trackId?: number; url?: string } | null>(null);
  const autoDone = useRef<string | null>(null);

  useEffect(() => {
    api.subtitlePrefs().then(setPrefs).catch(() => {});
  }, []);

  // Ask addons for subtitles whenever a new title starts.
  const videoId = nowPlaying?.context.videoId ?? null;
  useEffect(() => {
    setAddonSubs([]);
    last.current = null;
    if (!nowPlaying) return;
    let alive = true;
    setLoading(true);
    const fromStream = (nowPlaying.streamSubtitles ?? []).map((s) => ({ ...s, addonName: "This source" }));
    api
      .subtitles(nowPlaying.kind, nowPlaying.context.videoId, fromStream)
      .then((subs) => alive && setAddonSubs(subs))
      .catch(() => {})
      .finally(() => alive && setLoading(false));
    return () => {
      alive = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [videoId]);

  const subs = state.tracks.filter((t) => t.kind === "sub");
  const audioTracks = state.tracks.filter((t) => t.kind === "audio");
  const fileTracks = subs.filter((t) => !(t.external && addonSubs.some((s) => sameUrl(s.url, t.source))));
  const activeTrack = subs.find((t) => t.selected) ?? null;
  const activeUrl = activeTrack?.external ? (addonSubs.find((s) => sameUrl(s.url, activeTrack.source))?.url ?? null) : null;

  const selectTrack = useCallback((id: number | null) => {
    if (id != null) last.current = { trackId: id };
    player.set("sid", id ?? "no").catch(() => {});
  }, []);

  const selectAddon = useCallback(
    async (s: SubtitleSource) => {
      last.current = { url: s.url };
      const loaded = subs.find((t) => t.external && sameUrl(t.source, s.url));
      if (loaded) {
        await player.set("sid", loaded.id).catch(() => {});
        return;
      }
      setPendingUrl(s.url);
      try {
        await api.addSubtitle(s.url, addonLabel(s), s.lang, true);
      } finally {
        setPendingUrl(null);
      }
    },
    [subs],
  );

  const selectAudio = useCallback((id: number) => {
    player.set("aid", id).catch(() => {});
  }, []);

  /** The best subtitle to turn on when the person hasn't picked one. */
  const bestMatch = useCallback((): { track?: Track; addon?: SubtitleSource } | null => {
    const want = baseLang(prefs?.language ?? "en");
    const full = subs.filter((t) => !t.forced);
    const track = full.find((t) => baseLang(t.lang) === want);
    if (track) return { track };
    const addon = addonSubs.find((s) => baseLang(s.lang) === want);
    if (addon) return { addon };
    if (full[0]) return { track: full[0] };
    if (addonSubs[0]) return { addon: addonSubs[0] };
    return null;
  }, [prefs, subs, addonSubs]);

  const toggle = useCallback(async (): Promise<string> => {
    if (activeTrack) {
      player.set("sid", "no").catch(() => {});
      return "Subtitles off";
    }
    const prev = last.current;
    const prevTrack = prev?.trackId != null ? subs.find((t) => t.id === prev.trackId) : undefined;
    const prevAddon = prev?.url ? addonSubs.find((s) => s.url === prev.url) : undefined;
    const pick = prevTrack ? { track: prevTrack } : prevAddon ? { addon: prevAddon } : bestMatch();
    if (!pick) return loadingAddonSubs ? "Still looking for subtitles" : "No subtitles for this video";
    if (pick.track) {
      selectTrack(pick.track.id);
      return `Subtitles: ${trackLabel(pick.track).name}`;
    }
    try {
      await selectAddon(pick.addon!);
      return `Subtitles: ${addonLabel(pick.addon!)}`;
    } catch (e) {
      return `Couldn't load subtitles: ${e}`;
    }
  }, [activeTrack, subs, addonSubs, bestMatch, loadingAddonSubs, selectTrack, selectAddon]);

  // "Show subtitles automatically": mpv already picks a matching track from
  // the file. When the file has none, load the best addon match once.
  useEffect(() => {
    if (!prefs?.autoSubtitles || !fileKey || !state.loaded || loadingAddonSubs) return;
    if (autoDone.current === fileKey || state.tracks.length === 0) return;
    autoDone.current = fileKey;
    if (activeTrack && !activeTrack.forced) return;
    const want = baseLang(prefs.language ?? "en");
    if (subs.some((t) => !t.forced && baseLang(t.lang) === want)) return;
    const addon = addonSubs.find((s) => baseLang(s.lang) === want);
    if (addon) selectAddon(addon).catch(() => {});
  }, [prefs, fileKey, state.loaded, state.tracks.length, loadingAddonSubs, activeTrack, subs, addonSubs, selectAddon]);

  const delay = state.subDelay ?? 0;
  const nudgeDelay = useCallback(
    (delta: number) => {
      const next = Math.round((delay + delta) * 10) / 10;
      player.set("sub-delay", next).catch(() => {});
      return `Subtitle delay ${next > 0 ? "+" : ""}${next.toFixed(1)} s`;
    },
    [delay],
  );
  const resetDelay = useCallback(() => {
    player.set("sub-delay", 0).catch(() => {});
  }, []);

  const savePrefs = useCallback((next: SubtitlePrefs) => {
    setPrefs(next);
    api.setSubtitlePrefs(next).catch(() => {});
  }, []);

  return useMemo(
    () => ({
      prefs,
      fileTracks,
      audioTracks,
      addonSubs,
      loadingAddonSubs,
      pendingUrl,
      activeTrack,
      activeUrl,
      delay,
      selectTrack,
      selectAddon,
      selectAudio,
      toggle,
      nudgeDelay,
      resetDelay,
      savePrefs,
    }),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [prefs, state.tracks, addonSubs, loadingAddonSubs, pendingUrl, delay, selectAddon, toggle, nudgeDelay, savePrefs],
  );
}
