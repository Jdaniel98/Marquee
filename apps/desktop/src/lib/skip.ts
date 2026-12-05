import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api, type Segment, type SkipPrefs } from "./api";
import { player, type PlayerState } from "./player";
import type { NowPlaying } from "./upNext";

/** Countdown before an automatic skip, so it can be cancelled. */
export const AUTO_SKIP_SECS = 3;

export const SKIP_LABEL: Record<Segment["kind"], string> = {
  intro: "Skip Intro",
  recap: "Skip Recap",
  credits: "Skip Credits",
  preview: "Skip Preview",
};

const segKey = (s: Segment) => `${s.kind}@${s.start.toFixed(1)}`;

interface Options {
  /** A key for the current file; segments reload when it changes. */
  fileKey: string | null;
  nowPlaying: NowPlaying | null;
  state: PlayerState;
}

/**
 * Finds the skippable segment under the playhead, offers a skip button,
 * and skips intros and recaps by itself when the viewer has asked for that.
 */
export function useSkip({ fileKey, nowPlaying, state }: Options) {
  const [segments, setSegments] = useState<Segment[]>([]);
  const [prefs, setPrefs] = useState<SkipPrefs>({ intro: false, recap: false });
  const [countdown, setCountdown] = useState<number | null>(null);
  const fetchedFor = useRef<string | null>(null);
  // Segments already skipped or declined: don't auto-skip them again when
  // the viewer seeks back into them.
  const handled = useRef<Set<string>>(new Set());

  useEffect(() => {
    api.skipPrefs().then(setPrefs).catch(() => {});
  }, []);

  useEffect(() => {
    setSegments([]);
    setCountdown(null);
    handled.current = new Set();
    fetchedFor.current = null;
  }, [fileKey]);

  // Look segments up once the file has loaded and its duration is known.
  const duration = state.duration;
  useEffect(() => {
    if (!fileKey || !state.loaded || !duration || fetchedFor.current === fileKey) return;
    fetchedFor.current = fileKey;
    const key = fileKey;
    const query = nowPlaying
      ? {
          kind: nowPlaying.kind,
          metaId: nowPlaying.context.metaId,
          season: nowPlaying.context.season ?? null,
          episode: nowPlaying.context.episode ?? null,
          duration,
        }
      : null;
    api
      .skipSegments(query)
      .then((s) => {
        if (fetchedFor.current === key) setSegments(s);
      })
      .catch(() => {});
  }, [fileKey, state.loaded, duration, nowPlaying]);

  const pos = state.position ?? 0;
  const dur = duration ?? Infinity;

  // Credits that run to the end hand over to Up Next; credits followed by
  // more content (a mid-credits scene) get a skip button.
  const active = useMemo(
    () =>
      segments.find((s) => {
        const end = s.end ?? dur;
        const skippable = s.kind !== "credits" || (s.end !== null && s.end < dur - 5);
        return skippable && pos >= s.start && pos < end - 0.75;
      }) ?? null,
    [segments, pos, dur],
  );

  const creditsStart = useMemo(() => {
    const ends = segments.filter((s) => (s.kind === "credits" || s.kind === "preview") && (s.end === null || s.end >= dur - 5));
    return ends.length ? Math.min(...ends.map((s) => s.start)) : null;
  }, [segments, dur]);

  const skip = useCallback(() => {
    if (!active) return;
    handled.current.add(segKey(active));
    setCountdown(null);
    const to = active.end ?? dur;
    if (Number.isFinite(to)) player.seekTo(to).catch(() => {});
  }, [active, dur]);

  const watch = useCallback(() => {
    if (active) handled.current.add(segKey(active));
    setCountdown(null);
  }, [active]);

  // Auto-skip intros and recaps, after a short cancellable countdown.
  const auto = active !== null && (active.kind === "intro" || active.kind === "recap") && prefs[active.kind] && !handled.current.has(segKey(active)) && !state.paused;
  const activeKey = active ? segKey(active) : null;
  useEffect(() => {
    if (!auto) {
      setCountdown(null);
      return;
    }
    const startedAt = performance.now();
    setCountdown(AUTO_SKIP_SECS);
    const t = window.setInterval(() => {
      const left = AUTO_SKIP_SECS - (performance.now() - startedAt) / 1000;
      if (left <= 0) {
        window.clearInterval(t);
        skip();
      } else {
        setCountdown(left);
      }
    }, 100);
    return () => window.clearInterval(t);
    // Restart only when the segment changes, not on every position tick.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [auto, activeKey]);

  const toggleAlways = useCallback(
    (kind: "intro" | "recap") => {
      const next = { ...prefs, [kind]: !prefs[kind] };
      setPrefs(next);
      if (active) handled.current.add(segKey(active));
      api.setSkipPrefs(next).catch(() => {});
    },
    [prefs, active],
  );

  return { active, countdown, skip, watch, prefs, toggleAlways, creditsStart, segments };
}
