import { useEffect, useRef, useState } from "react";
import { api, episodeLabel, type DiaryEntry } from "../lib/api";
import { Close, Heart } from "./icons";
import { StarInput } from "./Stars";

interface Props {
  entry: DiaryEntry;
  onChange: (entry: DiaryEntry) => void;
  onMore: (entry: DiaryEntry) => void;
  onClose: () => void;
}

const HIDE_AFTER_MS = 14_000;

/** "Logged to your Diary", with a quick rating and like, after a finish. */
export function RateToast({ entry, onChange, onMore, onClose }: Props) {
  const [hovered, setHovered] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const timer = useRef<number | undefined>(undefined);

  useEffect(() => {
    if (hovered) return;
    timer.current = window.setTimeout(onClose, HIDE_AFTER_MS);
    return () => window.clearTimeout(timer.current);
  }, [hovered, onClose, entry]);

  const update = (patch: Partial<Pick<DiaryEntry, "rating" | "liked">>) => {
    const next = { ...entry, ...patch };
    onChange(next);
    api
      .diaryUpdate(entry.id, { rating: next.rating, liked: next.liked, note: next.note, rewatch: next.rewatch })
      .then(onChange)
      .catch((e) => setError(String(e)));
  };

  const ep = episodeLabel(entry.season, entry.episode);
  return (
    <aside
      className="rate-toast glass"
      onMouseEnter={() => setHovered(true)}
      onMouseLeave={() => setHovered(false)}
      aria-label="Logged to your Diary"
    >
      {entry.poster && <img src={entry.poster} alt="" draggable={false} />}
      <div className="rate-body">
        <p className="eyebrow">{entry.rewatch ? "Rewatch logged" : "Logged to your Diary"}</p>
        <b>{entry.name}</b>
        {ep && <span className="muted">{[ep, entry.episodeTitle].filter(Boolean).join(" · ")}</span>}
        <div className="rate-line">
          <StarInput value={entry.rating} onChange={(rating) => update({ rating })} size={22} />
          <button
            className={`icon-btn small ${entry.liked ? "liked" : ""}`}
            onClick={() => update({ liked: !entry.liked })}
            aria-pressed={entry.liked}
            aria-label="Like"
          >
            <Heart filled={entry.liked} width={18} height={18} />
          </button>
          <button className="link-btn" onClick={() => onMore(entry)}>
            Add a note
          </button>
        </div>
        {error && <span className="sheet-error">{error}</span>}
      </div>
      <button className="icon-btn small close" onClick={onClose} aria-label="Dismiss">
        <Close width={16} height={16} />
      </button>
    </aside>
  );
}
