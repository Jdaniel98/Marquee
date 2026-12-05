import { useState } from "react";
import type { EpisodeArt, Progress, Video } from "../lib/api";
import { Play } from "./icons";

interface Props {
  video: Video;
  art?: EpisodeArt;
  progress?: Progress;
  /** The show's own artwork, used when the episode has no still. */
  showArt?: string | null;
  onPlay: () => void;
}

const dateFormat = new Intl.DateTimeFormat(undefined, { day: "numeric", month: "short", year: "numeric" });

function airDate(art?: EpisodeArt, video?: Video): Date | null {
  const raw = art?.airDate ?? video?.released;
  if (!raw) return null;
  const d = new Date(raw);
  return Number.isNaN(d.getTime()) ? null : d;
}

/** An Apple TV-style episode card: a 16:9 still, then title, runtime, date and summary. */
export function EpisodeCard({ video, art, progress, showArt, onPlay }: Props) {
  // Images that failed to load, by URL. Tracking the URL (not a flag) matters:
  // the addon's thumbnail can 404 before TMDB's still arrives, and the TMDB
  // still must still get its chance.
  const [failed, setFailed] = useState<string[]>([]);
  const [loaded, setLoaded] = useState<string | null>(null);

  const full = [art?.still, video.thumbnail].find((u): u is string => !!u && !failed.includes(u)) ?? null;
  const stillLoaded = loaded === full;
  const preview = art?.stillSmall ?? null;
  const date = airDate(art, video);
  const upcoming = date !== null && date.getTime() > Date.now();
  const pct = progress ? (progress.finished ? 100 : Math.min(100, (progress.position / progress.duration) * 100)) : 0;
  const meta = [art?.runtime ? `${art.runtime} min` : null, date ? (upcoming ? `Coming ${dateFormat.format(date)}` : dateFormat.format(date)) : null]
    .filter(Boolean)
    .join(" · ");
  const number = video.episode ?? null;

  return (
    <button className={`episode ${upcoming ? "upcoming" : ""}`} data-focusable onClick={onPlay}>
      <div className="episode-art">
        {full ? (
          <>
            {preview && <div className="episode-preview" style={{ backgroundImage: `url(${preview})` }} />}
            <img
              key={full}
              className={`episode-still ${stillLoaded ? "loaded" : ""}`}
              src={full}
              alt=""
              loading="lazy"
              decoding="async"
              draggable={false}
              onLoad={() => setLoaded(full)}
              onError={() => setFailed((f) => [...f, full])}
            />
          </>
        ) : (
          // No still: the show's artwork, framed differently per episode, with the number large.
          <div className="episode-fallback">
            {showArt && (
              <div
                className="episode-fallback-art"
                style={{
                  backgroundImage: `url(${showArt})`,
                  backgroundPosition: `${((number ?? 1) * 23) % 100}% ${30 + (((number ?? 1) * 11) % 40)}%`,
                }}
              />
            )}
            {number !== null && <span className="episode-fallback-num">{number}</span>}
          </div>
        )}
        <span className="episode-play" aria-hidden>
          <Play width={22} height={22} />
        </span>
        {progress && (
          <div className="resume-bar">
            <div style={{ width: `${pct}%` }} />
          </div>
        )}
      </div>
      <span className="episode-num">{number !== null ? `Episode ${number}` : "Special"}</span>
      <b className="episode-title">{video.title ?? (number !== null ? `Episode ${number}` : "Episode")}</b>
      {meta && <span className="episode-meta">{meta}</span>}
      {video.overview && <span className="episode-overview">{video.overview}</span>}
    </button>
  );
}
