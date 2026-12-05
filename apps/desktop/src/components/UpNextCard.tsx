import { episodeLabel, type UpNext } from "../lib/api";
import { Close, Play } from "./icons";

interface Props {
  next: UpNext;
  /** Seconds until autoplay, or null when it won't autoplay. */
  countdown: number | null;
  countdownTotal: number;
  /** After several autoplays in a row without input, ask first. */
  askStillWatching: boolean;
  onPlay: () => void;
  onChooseSource: () => void;
  onDismiss: () => void;
}

const COUNTDOWN_RADIUS = 15;
const CIRCUMFERENCE = 2 * Math.PI * COUNTDOWN_RADIUS;

export function UpNextCard({ next, countdown, countdownTotal, askStillWatching, onPlay, onChooseSource, onDismiss }: Props) {
  const v = next.video;
  const label = episodeLabel(v.season, v.episode);
  const art = v.thumbnail ?? next.background;
  const canPlay = next.stream !== null;

  return (
    <aside className="up-next glass" aria-label="Up next" aria-live="polite">
      <div className="up-next-art" style={art ? { backgroundImage: `url(${art})` } : undefined} />
      <div className="up-next-body">
        <p className="eyebrow">{askStillWatching ? "Still watching?" : "Up next"}</p>
        <b className="up-next-title">{v.title ?? next.metaName}</b>
        <span className="up-next-meta">
          {[label, canPlay ? next.stream?.addonName : "Choose a source to continue"].filter(Boolean).join(" · ")}
        </span>
        <div className="up-next-actions">
          {canPlay ? (
            <button className="btn primary" onClick={onPlay} autoFocus>
              {countdown !== null ? (
                <svg className="countdown" width="22" height="22" viewBox="0 0 36 36" aria-hidden="true">
                  <circle cx="18" cy="18" r={COUNTDOWN_RADIUS} fill="none" stroke="rgba(0,0,0,0.15)" strokeWidth="4" />
                  <circle
                    cx="18"
                    cy="18"
                    r={COUNTDOWN_RADIUS}
                    fill="none"
                    stroke="currentColor"
                    strokeWidth="4"
                    strokeLinecap="round"
                    strokeDasharray={CIRCUMFERENCE}
                    strokeDashoffset={CIRCUMFERENCE * (1 - countdown / countdownTotal)}
                    transform="rotate(-90 18 18)"
                  />
                </svg>
              ) : (
                <Play width={16} height={16} />
              )}
              {askStillWatching ? "Keep watching" : countdown !== null ? `Playing in ${Math.ceil(countdown)}` : "Play now"}
            </button>
          ) : (
            <button className="btn primary" onClick={onChooseSource} autoFocus>
              Choose source
            </button>
          )}
          <button className="icon-btn" onClick={onDismiss} aria-label={askStillWatching ? "Stop watching" : "Cancel autoplay"}>
            <Close width={18} height={18} />
          </button>
        </div>
      </div>
    </aside>
  );
}
