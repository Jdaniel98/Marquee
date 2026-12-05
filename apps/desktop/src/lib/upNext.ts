import { useCallback, useEffect, useRef, useState } from "react";
import { api, episodeLabel, type PlayContext, type UpNext } from "./api";
import type { PlayerState } from "./player";

/** What's playing, as far as autoplay needs to know. */
export interface NowPlaying {
  kind: string;
  context: PlayContext;
  heading: string;
  bingeGroup: string | null;
  addonUrl: string | null;
}

/** Look up the next episode this long before the end. */
const PREFETCH_SECS = 60;
/** Show the Up Next card this long before the end. */
const SHOW_SECS = 30;
/** Countdown after the episode ends before the next one starts. */
export const COUNTDOWN_SECS = 5;
/** Autoplays in a row without any input before asking "Still watching?". */
const STILL_WATCHING_AFTER = 3;
/** Shorter than this and it isn't treated as an episode (trailers, clips). */
const MIN_EPISODE_SECS = 300;

export function contextFor(next: UpNext): { context: PlayContext; heading: string } {
  const v = next.video;
  return {
    context: {
      videoId: v.id,
      metaId: next.metaId,
      kind: "series",
      name: next.metaName,
      poster: next.poster,
      background: next.background,
      season: v.season ?? null,
      episode: v.episode ?? null,
    },
    heading: [next.metaName, episodeLabel(v.season, v.episode), v.title].filter(Boolean).join(" · "),
  };
}

interface Options {
  nowPlaying: NowPlaying | null;
  state: PlayerState;
  onAdvance: (np: NowPlaying) => void;
  onChooseSource: (kind: string, context: PlayContext, heading: string) => void;
  onStop: () => void;
  onError: (message: string) => void;
}

export function useUpNext({ nowPlaying, state, onAdvance, onChooseSource, onStop, onError }: Options) {
  const [next, setNext] = useState<UpNext | null>(null);
  const [dismissed, setDismissed] = useState(false);
  const [countdown, setCountdown] = useState<number | null>(null);
  const fetchedFor = useRef<string | null>(null);
  const streak = useRef(0);
  const [streakSnapshot, setStreakSnapshot] = useState(0);
  const advancing = useRef(false);

  const videoId = nowPlaying?.context.videoId ?? null;
  const isEpisode = nowPlaying?.context.season != null;
  const remaining = state.duration != null && state.position != null ? state.duration - state.position : null;
  const longEnough = (state.duration ?? 0) >= MIN_EPISODE_SECS;

  // New video: start over.
  useEffect(() => {
    setNext(null);
    setDismissed(false);
    setCountdown(null);
    advancing.current = false;
  }, [videoId]);

  // Any input resets the "still watching" streak.
  useEffect(() => {
    const reset = () => {
      streak.current = 0;
      setStreakSnapshot(0);
    };
    window.addEventListener("keydown", reset);
    window.addEventListener("pointerdown", reset);
    return () => {
      window.removeEventListener("keydown", reset);
      window.removeEventListener("pointerdown", reset);
    };
  }, []);

  // Prefetch the next episode and a matching source a minute before the end.
  useEffect(() => {
    if (!nowPlaying || !isEpisode || !longEnough || remaining == null || remaining > PREFETCH_SECS) return;
    if (fetchedFor.current === nowPlaying.context.videoId) return;
    fetchedFor.current = nowPlaying.context.videoId;
    const forVideo = nowPlaying.context.videoId;
    api
      .upNext(nowPlaying.kind, nowPlaying.context.metaId, forVideo, nowPlaying.bingeGroup, nowPlaying.addonUrl)
      .then((n) => {
        if (fetchedFor.current === forVideo) setNext(n);
      })
      .catch(() => {});
  }, [nowPlaying, isEpisode, longEnough, remaining]);

  const askStillWatching = streakSnapshot >= STILL_WATCHING_AFTER;
  const show = next !== null && !dismissed && (state.ended || (remaining != null && remaining <= SHOW_SECS));
  const autoplay = show && state.ended && next?.stream != null && !askStillWatching;

  const play = useCallback(
    async (auto: boolean) => {
      if (!next?.stream || !nowPlaying || advancing.current) return;
      const item = next.stream.item;
      if (item.kind.kind !== "playable") return;
      advancing.current = true;
      const { context, heading } = contextFor(next);
      try {
        await api.play(item.kind.url, context, item.stream.behaviorHints?.proxyHeaders?.request ?? {});
        streak.current = auto ? streak.current + 1 : 0;
        setStreakSnapshot(streak.current);
        onAdvance({ kind: nowPlaying.kind, context, heading, bingeGroup: item.bingeGroup, addonUrl: next.stream.addonUrl });
      } catch (e) {
        advancing.current = false;
        onError(String(e));
      }
    },
    [next, nowPlaying, onAdvance, onError],
  );

  // Count down once the episode has ended, then play.
  useEffect(() => {
    if (!autoplay) {
      setCountdown(null);
      return;
    }
    const start = performance.now();
    setCountdown(COUNTDOWN_SECS);
    const t = window.setInterval(() => {
      const left = COUNTDOWN_SECS - (performance.now() - start) / 1000;
      if (left <= 0) {
        window.clearInterval(t);
        setCountdown(0);
        play(true);
      } else {
        setCountdown(left);
      }
    }, 100);
    return () => window.clearInterval(t);
  }, [autoplay, play]);

  const chooseSource = useCallback(() => {
    if (!next || !nowPlaying) return;
    const { context, heading } = contextFor(next);
    onChooseSource(nowPlaying.kind, context, heading);
  }, [next, nowPlaying, onChooseSource]);

  const dismiss = useCallback(() => {
    if (askStillWatching) onStop();
    else setDismissed(true);
  }, [askStillWatching, onStop]);

  return {
    next: show ? next : null,
    countdown: autoplay ? countdown : null,
    askStillWatching,
    play: () => play(false),
    chooseSource,
    dismiss,
  };
}
