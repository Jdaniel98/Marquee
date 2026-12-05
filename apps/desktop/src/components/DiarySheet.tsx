import { useState } from "react";
import { api, episodeLabel, type DiaryEntry, type DiaryInput } from "../lib/api";
import { Close, Heart, Repeat, Trash } from "./icons";
import { StarInput } from "./Stars";

export type DiaryTarget = { mode: "new"; input: DiaryInput } | { mode: "edit"; entry: DiaryEntry };

interface Props {
  target: DiaryTarget;
  onClose: () => void;
  onSaved: (entry: DiaryEntry) => void;
  onDeleted: (id: number) => void;
}

/** `YYYY-MM-DD` in local time, for the date field. */
const toDateInput = (ms: number) => {
  const d = new Date(ms);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
};

/**
 * The picked day, keeping the original time when the day didn't change and
 * using the current time for today, so entries on one day stay in order.
 */
function fromDateInput(value: string, original: number): number {
  if (value === toDateInput(original)) return original;
  if (value === toDateInput(Date.now())) return Date.now();
  const [y, m, d] = value.split("-").map(Number);
  return new Date(y, m - 1, d, 21, 0, 0).getTime();
}

/** Log a watch, or edit one: date, rating, like, rewatch and a note. */
export function DiarySheet({ target, onClose, onSaved, onDeleted }: Props) {
  const base = target.mode === "edit" ? target.entry : null;
  const original = base?.watchedAt ?? Date.now();
  const [date, setDate] = useState(toDateInput(original));
  const [rating, setRating] = useState<number | null>(base?.rating ?? null);
  const [liked, setLiked] = useState(base?.liked ?? false);
  const [rewatch, setRewatch] = useState(base?.rewatch ?? false);
  const [note, setNote] = useState(base?.note ?? "");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [confirmDelete, setConfirmDelete] = useState(false);

  const info = target.mode === "edit" ? target.entry : target.input;
  const ep = episodeLabel(info.season ?? null, info.episode ?? null);

  const save = async () => {
    setBusy(true);
    setError(null);
    try {
      const watchedAt = fromDateInput(date, original);
      const saved =
        target.mode === "edit"
          ? await api.diaryUpdate(target.entry.id, { watchedAt, rating, liked, note: note || null, rewatch })
          : await api.diaryAdd({ ...target.input, watchedAt, rating, liked, note: note || null });
      onSaved(saved);
    } catch (e) {
      setError(String(e));
      setBusy(false);
    }
  };

  const remove = async () => {
    if (target.mode !== "edit") return;
    if (!confirmDelete) {
      setConfirmDelete(true);
      return;
    }
    try {
      await api.diaryDelete(target.entry.id);
      onDeleted(target.entry.id);
    } catch (e) {
      setError(String(e));
    }
  };

  return (
    <div className="sheet-scrim" onClick={onClose}>
      <aside
        className="sheet diary-sheet"
        onClick={(e) => e.stopPropagation()}
        onKeyDown={(e) => e.key === "Escape" && onClose()}
        aria-label={target.mode === "edit" ? "Edit diary entry" : "Log to diary"}
      >
        <header className="sheet-head">
          <div className="diary-sheet-title">
            {info.poster && <img src={info.poster} alt="" draggable={false} />}
            <div>
              <p className="eyebrow">{target.mode === "edit" ? "Diary entry" : "Log to diary"}</p>
              <h2>{info.name}</h2>
              {(ep || info.episodeTitle) && <p className="muted">{[ep, info.episodeTitle].filter(Boolean).join(" · ")}</p>}
            </div>
          </div>
          <button className="icon-btn" onClick={onClose} aria-label="Close">
            <Close />
          </button>
        </header>

        <div className="diary-form">
          <label className="field">
            <span>Watched on</span>
            <input type="date" value={date} max={toDateInput(Date.now())} onChange={(e) => e.target.value && setDate(e.target.value)} />
          </label>

          <div className="field">
            <span>Rating</span>
            <div className="rating-line">
              <StarInput value={rating} onChange={setRating} />
              <span className="muted">{rating ? `${rating / 2} / 5` : "Not rated"}</span>
            </div>
          </div>

          <div className="toggle-row">
            <button className={`chip-toggle ${liked ? "on liked" : ""}`} onClick={() => setLiked((v) => !v)} aria-pressed={liked}>
              <Heart filled={liked} width={16} height={16} /> {liked ? "Liked" : "Like"}
            </button>
            {target.mode === "edit" && (
              <button className={`chip-toggle ${rewatch ? "on" : ""}`} onClick={() => setRewatch((v) => !v)} aria-pressed={rewatch}>
                <Repeat width={16} height={16} /> Rewatch
              </button>
            )}
          </div>

          <label className="field">
            <span>Note</span>
            <textarea
              value={note}
              onChange={(e) => setNote(e.target.value)}
              placeholder="What stayed with you?"
              rows={5}
              maxLength={2000}
            />
          </label>
          {error && <p className="sheet-error">{error}</p>}
        </div>

        <footer className="diary-actions">
          {target.mode === "edit" ? (
            <button className={`btn ghost danger ${confirmDelete ? "armed" : ""}`} onClick={remove}>
              <Trash width={16} height={16} /> {confirmDelete ? "Delete for good?" : "Delete"}
            </button>
          ) : (
            <span />
          )}
          <div className="row-actions">
            <button className="btn" onClick={onClose}>
              Cancel
            </button>
            <button className="btn primary" onClick={save} disabled={busy}>
              {busy ? "Saving…" : target.mode === "edit" ? "Save" : "Log"}
            </button>
          </div>
        </footer>
      </aside>
    </div>
  );
}
