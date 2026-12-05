import { useCallback, useEffect, useMemo, useState } from "react";
import { Calendar, Heart, Note, Repeat } from "../components/icons";
import { StarRating } from "../components/Stars";
import { api, episodeLabel, type DiaryEntry, type DiaryStats } from "../lib/api";

interface Props {
  /** Bumped when an entry is added or changed elsewhere. */
  version: number;
  onEdit: (entry: DiaryEntry) => void;
  onOpen: (kind: string, id: string) => void;
}

const monthKey = (ms: number) => {
  const d = new Date(ms);
  return `${d.getFullYear()}-${d.getMonth()}`;
};
const monthName = (ms: number) => new Date(ms).toLocaleDateString(undefined, { month: "long", year: "numeric" });

function hours(minutes: number) {
  if (minutes < 60) return `${minutes} min`;
  const h = minutes / 60;
  return `${h < 10 ? h.toFixed(1) : Math.round(h)} h`;
}

/** Everything watched, by month, newest first, with totals for the year. */
export function Diary({ version, onEdit, onOpen }: Props) {
  const [year, setYear] = useState<number | null>(new Date().getFullYear());
  const [entries, setEntries] = useState<DiaryEntry[] | null>(null);
  const [stats, setStats] = useState<DiaryStats | null>(null);
  const [more, setMore] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(() => {
    setError(null);
    api
      .diary(year)
      .then((list) => {
        setEntries(list);
        setMore(list.length === 200);
      })
      .catch((e) => setError(String(e)));
    api.diaryStats(year).then(setStats).catch(() => {});
  }, [year]);

  useEffect(load, [load, version]);

  // Years with entries, plus the current one, and "All".
  const years = useMemo(() => {
    const ys = new Set(stats?.years ?? []);
    ys.add(new Date().getFullYear());
    return [...ys].sort((a, b) => b - a);
  }, [stats]);

  const loadMore = async () => {
    if (!entries?.length) return;
    const next = await api.diary(year, entries[entries.length - 1].watchedAt);
    setEntries([...entries, ...next.filter((e) => !entries.some((x) => x.id === e.id))]);
    setMore(next.length === 200);
  };

  const groups = useMemo(() => {
    const out: { key: string; label: string; items: DiaryEntry[] }[] = [];
    for (const e of entries ?? []) {
      const key = monthKey(e.watchedAt);
      const last = out[out.length - 1];
      if (last?.key === key) last.items.push(e);
      else out.push({ key, label: monthName(e.watchedAt), items: [e] });
    }
    return out;
  }, [entries]);

  return (
    <div className="diary">
      <div className="diary-top">
        <div className="segmented wide" role="tablist" aria-label="Year">
          {years.slice(0, 6).map((y) => (
            <button key={y} role="tab" aria-selected={year === y} className={year === y ? "on" : ""} onClick={() => setYear(y)}>
              {y}
            </button>
          ))}
          <button role="tab" aria-selected={year === null} className={year === null ? "on" : ""} onClick={() => setYear(null)}>
            All time
          </button>
        </div>
      </div>

      {stats && stats.entries > 0 && (
        <dl className="diary-stats">
          <div>
            <dt>Films</dt>
            <dd>{stats.films}</dd>
          </div>
          <div>
            <dt>Episodes</dt>
            <dd>{stats.episodes}</dd>
          </div>
          <div>
            <dt>Shows</dt>
            <dd>{stats.shows}</dd>
          </div>
          <div>
            <dt>Watched</dt>
            <dd>{hours(stats.minutes)}</dd>
          </div>
          <div>
            <dt>Average</dt>
            <dd>{stats.averageRating != null ? `${stats.averageRating.toFixed(1)}★` : "–"}</dd>
          </div>
          <div>
            <dt>Liked</dt>
            <dd>{stats.liked}</dd>
          </div>
        </dl>
      )}

      {error && <p className="sheet-error">{error}</p>}

      {entries && entries.length === 0 && (
        <div className="empty-inline diary-empty">
          <Calendar width={18} height={18} />
          <span>
            {year === null ? "Nothing logged yet." : `Nothing logged in ${year}.`} Finish a film or an episode and it lands here
            by itself. To log something you watched elsewhere, open it and choose Log.
          </span>
        </div>
      )}

      {groups.map((g) => (
        <section key={g.key} className="diary-month">
          <h2>{g.label}</h2>
          <ol>
            {g.items.map((e) => {
              const d = new Date(e.watchedAt);
              const ep = episodeLabel(e.season, e.episode);
              return (
                <li key={e.id}>
                  <button className="diary-row" data-focusable onClick={() => onEdit(e)}>
                    <span className="diary-day">
                      <b>{d.getDate()}</b>
                      <span>{d.toLocaleDateString(undefined, { weekday: "short" })}</span>
                    </span>
                    <span className="diary-poster">{e.poster ? <img src={e.poster} alt="" draggable={false} /> : null}</span>
                    <span className="diary-title">
                      <b
                        onClick={(ev) => {
                          ev.stopPropagation();
                          onOpen(e.kind, e.metaId);
                        }}
                      >
                        {e.name}
                      </b>
                      <span>{ep ? [ep, e.episodeTitle].filter(Boolean).join(" · ") : e.kind === "movie" ? "Film" : "Series"}</span>
                      {e.note && <span className="diary-note">{e.note}</span>}
                    </span>
                    <span className="diary-marks">
                      <StarRating value={e.rating} />
                      {e.liked && <Heart filled width={15} height={15} className="liked" aria-label="Liked" />}
                      {e.rewatch && <Repeat width={15} height={15} aria-label="Rewatch" />}
                      {e.note && <Note width={15} height={15} aria-label="Has a note" />}
                    </span>
                  </button>
                </li>
              );
            })}
          </ol>
        </section>
      ))}
      {more && (
        <button className="btn" onClick={loadMore}>
          Show earlier
        </button>
      )}
    </div>
  );
}
