import { getCurrentWindow } from "@tauri-apps/api/window";
import { useEffect, useRef, useState } from "react";
import { formatTime, mbps, player, tooSlow, type PlayerState } from "../lib/player";
import type { TorrentStats } from "../lib/api";
import type { Subtitles } from "../lib/subtitles";
import { torrentLine } from "../lib/torrent";
import { airplay, type AirplayMode, type Prep } from "../lib/airplay";
import { AirplayIcon, Back10, Captions, Chevron, Expand, Fwd10, Gauge, Pause, Play, Volume } from "./icons";
import { TracksPanel } from "./TracksPanel";

interface Props {
  title: string;
  state: PlayerState;
  showHud: boolean;
  blurStress: boolean;
  subs: Subtitles;
  /** Engine numbers when playing a torrent. */
  torrent: TorrentStats | null;
  /** Whether a TV could play this over AirPlay, and how. */
  canAirplay: AirplayMode;
  airplayActive: boolean;
  /** A repackaged stream for the TV, when `canAirplay` is `prepare`. */
  airplayPrep: Prep;
  onAirplayPrepare: () => void;
  tracksOpen: boolean;
  onTracks: (open: boolean) => void;
  onToggleHud: () => void;
  onExit: () => void;
}

const IDLE_MS = 2500;

export function PlayerView({
  title,
  state,
  showHud,
  blurStress,
  subs,
  torrent,
  canAirplay,
  airplayActive,
  airplayPrep,
  onAirplayPrepare,
  tracksOpen,
  onTracks,
  onToggleHud,
  onExit,
}: Props) {
  const [chrome, setChrome] = useState(true);
  const [scrub, setScrub] = useState<number | null>(null);
  const timer = useRef<number | undefined>(undefined);
  const airplaySlot = useRef<HTMLSpanElement>(null);
  const bar = useRef<HTMLElement>(null);

  // Hide the controls after a moment without input; any movement brings them back.
  useEffect(() => {
    const wake = () => {
      setChrome(true);
      window.clearTimeout(timer.current);
      timer.current = window.setTimeout(() => setChrome(false), IDLE_MS);
    };
    wake();
    window.addEventListener("mousemove", wake);
    window.addEventListener("keydown", wake);
    return () => {
      window.removeEventListener("mousemove", wake);
      window.removeEventListener("keydown", wake);
      window.clearTimeout(timer.current);
    };
  }, []);

  const visible = chrome || tracksOpen || state.paused || !state.loaded || !!state.error;

  // Apple's AirPlay button is a native view drawn over this slot, so it has
  // to follow the controls: shown with them, hidden with them.
  const picker = canAirplay.mode === "direct" || (canAirplay.mode === "prepare" && airplayPrep === "ready");
  const showAirplay = visible && picker && !tracksOpen && !airplayActive;
  useEffect(() => {
    if (!showAirplay) {
      airplay.place(null);
      return;
    }
    const update = () => airplay.place(airplaySlot.current);
    update();
    // Again once the control bar has finished sliding in.
    const settle = window.setTimeout(update, 380);
    window.addEventListener("resize", update);
    return () => {
      window.clearTimeout(settle);
      window.removeEventListener("resize", update);
    };
  }, [showAirplay]);
  useEffect(() => () => void airplay.place(null), []);

  // mpv draws captions into the picture, so the control bar would cover
  // them. While it shows, lift them to just above it; then put them back
  // where the person set them.
  const basePos = subs.prefs?.position ?? 100;
  useEffect(() => {
    if (!state.loaded) return;
    const r = bar.current?.getBoundingClientRect();
    const lifted = r ? Math.floor((r.top / window.innerHeight) * 100) - 1 : basePos;
    const pos = visible ? Math.max(50, Math.min(basePos, lifted)) : basePos;
    player.set("sub-pos", pos).catch(() => {});
  }, [visible, state.loaded, basePos]);
  const dur = state.duration ?? 0;
  const pos = scrub ?? state.position ?? 0;
  const pct = dur > 0 ? (pos / dur) * 100 : 0;
  const bufferedPct = dur > 0 ? Math.min(100, ((state.position ?? 0) + (state.cacheAhead ?? 0)) / dur * 100) : 0;

  const toggleFullscreen = async () => {
    const w = getCurrentWindow();
    await w.setFullscreen(!(await w.isFullscreen()));
  };

  return (
    <div className={`player ${visible ? "chrome" : "idle"}`} onDoubleClick={toggleFullscreen}>
      <div className="click-layer" onClick={() => player.togglePause()} />

      <header className="top-bar" data-tauri-drag-region>
        <button className="icon-btn" onClick={onExit} aria-label="Back to library">
          <Chevron />
        </button>
        <div className="title" data-tauri-drag-region>
          <span>{title}</span>
          {state.gamma === "pq" || state.gamma === "hlg" ? <em className="badge">HDR</em> : null}
          {state.height && state.height >= 2000 ? <em className="badge">4K</em> : null}
        </div>
        <button className={`icon-btn ${showHud ? "on" : ""}`} onClick={onToggleHud} aria-label="Toggle stats">
          <Gauge />
        </button>
      </header>

      {(!state.loaded || state.buffering) && !state.error && (
        <div className="center-note">
          <div className="spinner" />
          <span>
            {state.loaded ? "Buffering" : "Opening"}
            {torrent ? ` · ${torrentLine(torrent)}` : state.netSpeed ? ` · ${mbps(state.netSpeed * 8)!.toFixed(1)} Mbps` : ""}
          </span>
          {tooSlow(state) && (
            <small>
              This source needs about {mbps(state.videoBitrate)!.toFixed(0)} Mbps. Try a lower-quality source.
            </small>
          )}
        </div>
      )}
      {state.error && (
        <div className="center-note error">
          <span>{state.error}</span>
          <button className="btn" onClick={onExit}>Back to library</button>
        </div>
      )}

      {blurStress && (
        <div className="stress" aria-hidden>
          {Array.from({ length: 6 }, (_, i) => (
            <div key={i} className="stress-panel" style={{ animationDelay: `${i * -0.7}s` }} />
          ))}
        </div>
      )}

      <footer className="control-bar glass" ref={bar}>
        <div className="timeline">
          <span className="time">{formatTime(pos)}</span>
          <div className="track">
            <div className="buffered" style={{ width: `${bufferedPct}%` }} />
            <div className="played" style={{ width: `${pct}%` }} />
            <input
              type="range"
              min={0}
              max={dur || 1}
              step={0.1}
              value={pos}
              disabled={!dur}
              onChange={(e) => setScrub(Number(e.target.value))}
              onPointerUp={() => {
                if (scrub != null) player.seekTo(scrub);
                setScrub(null);
              }}
              onKeyUp={() => {
                if (scrub != null) player.seekTo(scrub);
                setScrub(null);
              }}
              aria-label="Seek"
            />
          </div>
          <span className="time">-{formatTime(dur - pos)}</span>
        </div>

        <div className="buttons">
          <div className="group">
            <button className="icon-btn" onClick={() => player.set("mute", !state.muted)} aria-label="Mute">
              <Volume muted={state.muted} />
            </button>
            <input
              className="volume"
              type="range"
              min={0}
              max={100}
              value={state.muted ? 0 : (state.volume ?? 100)}
              onChange={(e) => player.set("volume", Number(e.target.value))}
              aria-label="Volume"
            />
          </div>
          <div className="group center">
            <button className="icon-btn" onClick={() => player.seekBy(-10)} aria-label="Back 10 seconds">
              <Back10 width={24} height={24} />
            </button>
            <button className="icon-btn big" onClick={() => player.togglePause()} aria-label={state.paused ? "Play" : "Pause"}>
              {state.paused ? <Play width={28} height={28} /> : <Pause width={28} height={28} />}
            </button>
            <button className="icon-btn" onClick={() => player.seekBy(10)} aria-label="Forward 10 seconds">
              <Fwd10 width={24} height={24} />
            </button>
          </div>
          <div className="group right">
            <select
              className="speed"
              value={String(state.speed ?? 1)}
              onChange={(e) => player.set("speed", Number(e.target.value))}
              aria-label="Playback speed"
            >
              {[0.75, 1, 1.25, 1.5, 2].map((s) => (
                <option key={s} value={String(s)}>{s}×</option>
              ))}
            </select>
            {picker ? (
              <span className="airplay-wrap">
                <span ref={airplaySlot} className="airplay-slot" title="AirPlay" />
                {canAirplay.mode === "prepare" && !airplayActive && (
                  <span className="airplay-hint" role="status">Ready. Choose your TV</span>
                )}
              </span>
            ) : canAirplay.mode === "prepare" ? (
              <button
                className="icon-btn"
                onClick={onAirplayPrepare}
                disabled={airplayPrep === "preparing"}
                title={airplayPrep === "preparing" ? "Preparing for your TV…" : canAirplay.reason}
                aria-label={airplayPrep === "preparing" ? "Preparing for your TV" : canAirplay.reason}
              >
                {airplayPrep === "preparing" ? <span className="spinner small" /> : <AirplayIcon />}
              </button>
            ) : (
              <button className="icon-btn" disabled title={canAirplay.reason} aria-label={canAirplay.reason}>
                <AirplayIcon />
              </button>
            )}
            <button
              className={`icon-btn ${tracksOpen ? "on" : ""}`}
              onClick={() => onTracks(!tracksOpen)}
              aria-label="Subtitles and audio"
              title="Subtitles and audio (C toggles subtitles)"
            >
              <Captions on={!!subs.activeTrack} />
            </button>
            <button className="icon-btn" onClick={toggleFullscreen} aria-label="Full screen">
              <Expand />
            </button>
          </div>
        </div>
      </footer>
      {tracksOpen && <TracksPanel subs={subs} onClose={() => onTracks(false)} />}
    </div>
  );
}
