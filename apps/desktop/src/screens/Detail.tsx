import { useEffect, useMemo, useState } from "react";
import { Calendar, Heart, Play } from "../components/icons";
import { StarRating } from "../components/Stars";
import { RatingsRow } from "../components/RatingsRow";
import { EpisodeCard } from "../components/EpisodeCard";
import { SaveControls } from "../components/SaveControls";
import { api, episodeLabel, titleRefFromMeta, type DiaryEntry, type DiaryInput, type EpisodeArt, type Meta, type PlayContext, type Progress, type Video } from "../lib/api";
import { formatTime, type MetaPreview } from "../lib/player";

interface Props {
  kind: string;
  id: string;
  preview?: MetaPreview;
  /** Bumped when returning from the player, to reload progress. */
  refreshKey: number;
  diaryVersion: number;
  onLog: (input: DiaryInput) => void;
  onEditDiary: (entry: DiaryEntry) => void;
  onShowDiary: () => void;
  onChooseSource: (context: PlayContext, heading: string) => void;
}

function contextFor(meta: Meta, video?: Video): PlayContext {
  return {
    videoId: video?.id ?? meta.id,
    metaId: meta.id,
    kind: meta.type,
    name: meta.name,
    poster: meta.poster,
    background: meta.background,
    season: video?.season ?? null,
    episode: video?.episode ?? null,
    episodeTitle: video?.title ?? null,
  };
}

function headingFor(meta: Meta, video?: Video): string {
  if (!video) return meta.name;
  const ep = episodeLabel(video.season, video.episode);
  return [meta.name, ep, video.title].filter(Boolean).join(" · ");
}

function People({ label, names }: { label: string; names: string[] }) {
  if (!names.length) return null;
  return (
    <div className="people">
      <span>{label}</span>
      <p>{names.slice(0, 8).join(", ")}</p>
    </div>
  );
}

/** "Watched 3 times · last 5 Dec ★★★★" for films, "12 episodes logged" for series. */
function WatchedLine({ entries, isSeries, onEdit, onShowDiary }: { entries: DiaryEntry[]; isSeries: boolean; onEdit: (e: DiaryEntry) => void; onShowDiary: () => void }) {
  if (entries.length === 0) return null;
  const last = entries[0];
  const when = new Date(last.watchedAt).toLocaleDateString(undefined, { day: "numeric", month: "short", year: "numeric" });
  if (isSeries) {
    const episodes = new Set(entries.filter((e) => e.videoId !== e.metaId).map((e) => e.videoId)).size;
    const ep = episodeLabel(last.season, last.episode);
    return (
      <button className="watched-line" onClick={onShowDiary}>
        <Calendar width={15} height={15} />
        {episodes > 0 ? `${episodes} ${episodes === 1 ? "episode" : "episodes"} logged` : "Logged"} · last {ep ? `${ep} on ` : ""}
        {when}
      </button>
    );
  }
  const times = entries.length;
  return (
    <button className="watched-line" onClick={() => onEdit(last)} title="Edit your latest diary entry">
      <Calendar width={15} height={15} />
      {times === 1 ? `Watched ${when}` : `Watched ${times} times · last ${when}`}
      <StarRating value={last.rating} size={13} />
      {last.liked && <Heart filled width={14} height={14} className="liked" />}
    </button>
  );
}

export function Detail({ kind, id, preview, refreshKey, diaryVersion, onLog, onEditDiary, onShowDiary, onChooseSource }: Props) {
  const [diary, setDiary] = useState<DiaryEntry[]>([]);
  useEffect(() => {
    api.diaryForTitle(id).then(setDiary).catch(() => {});
  }, [id, diaryVersion, refreshKey]);
  const [meta, setMeta] = useState<Meta | null>(null);
  const [progress, setProgress] = useState<Progress[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [season, setSeason] = useState<number | null>(null);

  useEffect(() => {
    let alive = true;
    api
      .meta(kind, id)
      .then(({ meta, progress }) => {
        if (!alive) return;
        setMeta(meta);
        setProgress(progress);
      })
      .catch((e) => alive && setError(String(e)));
    return () => {
      alive = false;
    };
  }, [kind, id, refreshKey]);

  const seasons = useMemo(() => {
    const set = new Set((meta?.videos ?? []).map((v) => v.season ?? 0));
    // Specials (season 0) go last.
    return [...set].sort((a, b) => (a === 0 ? 1 : b === 0 ? -1 : a - b));
  }, [meta]);

  const latest = progress[0];
  useEffect(() => {
    if (season === null && seasons.length) setSeason(latest?.season ?? seasons[0]);
  }, [seasons, latest, season]);

  const byVideo = useMemo(() => new Map(progress.map((p) => [p.videoId, p])), [progress]);

  // Full-resolution stills, runtimes and air dates for the season on screen.
  const [art, setArt] = useState<Map<number, EpisodeArt>>(new Map());
  const [hasKey, setHasKey] = useState<boolean | null>(null);
  const [artError, setArtError] = useState<string | null>(null);
  useEffect(() => {
    api.tmdbStatus().then(setHasKey).catch(() => setHasKey(false));
  }, []);
  useEffect(() => {
    setArt(new Map());
    setArtError(null);
    if (!meta || season === null || !meta.id.startsWith("tt") || meta.videos.length === 0) return;
    let alive = true;
    api
      .episodeArt(meta.id, season)
      .then((list) => alive && list && setArt(new Map(list.map((a) => [a.episode, a]))))
      .catch((e) => alive && setArtError(String(e)));
    return () => {
      alive = false;
    };
  }, [meta, season]);
  const episodes = (meta?.videos ?? [])
    .filter((v) => (v.season ?? 0) === season)
    .sort((a, b) => (a.episode ?? 0) - (b.episode ?? 0));

  const needsKey = hasKey === false && episodes.some((v) => !v.thumbnail);

  const shown = meta ?? preview;
  const bg = meta?.background ?? preview?.background;
  const isSeries = (meta?.videos.length ?? 0) > 0;

  const primary = () => {
    if (!meta) return;
    if (!isSeries) return onChooseSource(contextFor(meta), headingFor(meta));
    const resumeVideo = latest && meta.videos.find((v) => v.id === latest.videoId);
    const first = meta.videos.find((v) => (v.season ?? 0) === seasons[0]);
    const v = resumeVideo ?? first;
    if (v) onChooseSource(contextFor(meta, v), headingFor(meta, v));
  };

  const resumeLabel = (() => {
    if (!latest || latest.finished) return null;
    const ep = episodeLabel(latest.season, latest.episode);
    return `Resume${ep ? ` ${ep}` : ""} · ${formatTime(latest.position)}`;
  })();

  return (
    <main className="detail">
      <div className="backdrop" style={bg ? { backgroundImage: `url(${bg})` } : undefined} />
      <div className="backdrop-shade strong" />

      <section className="detail-hero">
        {meta?.logo ? (
          <img className="title-logo" src={meta.logo} alt={meta.name} draggable={false} />
        ) : (
          <h1>{shown?.name ?? " "}</h1>
        )}
        <p className="hero-meta">
          {[
            shown?.releaseInfo,
            meta?.runtime,
            shown?.genres?.slice(0, 3).join(" · "),
          ]
            .filter(Boolean)
            .join("  ·  ")}
        </p>
        <RatingsRow kind={kind} id={id} fallbackImdb={shown?.imdbRating} />
        <WatchedLine entries={diary} isSeries={isSeries} onEdit={onEditDiary} onShowDiary={onShowDiary} />
        {shown?.description && <p className="hero-desc wide">{shown.description}</p>}

        <div className="actions" data-row>
          <button className="btn primary big" data-focusable onClick={primary} disabled={!meta} autoFocus>
            <Play width={18} height={18} /> {resumeLabel ?? (isSeries ? "Play first episode" : "Play")}
          </button>
          {meta && <SaveControls title={titleRefFromMeta(meta)} />}
          {meta && (
            <button
              className="btn big"
              data-focusable
              title="Log a watch to your Diary"
              onClick={() =>
                onLog({ metaId: meta.id, kind: meta.type, name: meta.name, poster: meta.poster, background: meta.background })
              }
            >
              <Calendar width={16} height={16} /> Log
            </button>
          )}
        </div>
        {error && <p className="sheet-error">{error}</p>}
      </section>

      {meta && (
        <section className="detail-body">
          {isSeries && (
            <>
              <div className="season-tabs" data-row role="tablist">
                {seasons.map((s) => (
                  <button
                    key={s}
                    role="tab"
                    aria-selected={s === season}
                    className={`tab ${s === season ? "on" : ""}`}
                    data-focusable
                    onClick={() => setSeason(s)}
                  >
                    {s === 0 ? "Specials" : `Season ${s}`}
                  </button>
                ))}
              </div>
              <div className="episodes" data-row>
                {episodes.map((v) => (
                  <EpisodeCard
                    key={v.id}
                    video={v}
                    art={v.episode != null ? art.get(v.episode) : undefined}
                    progress={byVideo.get(v.id)}
                    showArt={meta.background}
                    onPlay={() => onChooseSource(contextFor(meta, v), headingFor(meta, v))}
                  />
                ))}
              </div>
              {artError && <p className="art-hint">Couldn't load episode artwork: {artError}</p>}
              {needsKey && (
                <p className="art-hint">
                  Episode stills are missing for this show. Add a free TMDB key in Addons to get full-resolution artwork.
                </p>
              )}
            </>
          )}

          <div className="credits">
            <People label="Director" names={meta.director} />
            <People label="Cast" names={meta.cast} />
            <People label="Writers" names={meta.writer} />
            {meta.country && <People label="Country" names={[meta.country]} />}
          </div>
        </section>
      )}
    </main>
  );
}
