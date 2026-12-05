import { useEffect, useState } from "react";
import { Close } from "../components/icons";
import { CatalogShelf } from "../components/Row";
import { api, episodeLabel, type CatalogRow, type Progress } from "../lib/api";
import type { MetaPreview } from "../lib/player";

interface Props {
  onOpen: (kind: string, id: string, preview?: MetaPreview) => void;
  onResume: (p: Progress) => void;
  onAddons: () => void;
}

export function Home({ onOpen, onResume, onAddons }: Props) {
  const [rows, setRows] = useState<CatalogRow[] | null>(null);
  const [resume, setResume] = useState<Progress[]>([]);
  const [focused, setFocused] = useState<MetaPreview | null>(null);

  useEffect(() => {
    api.homeRows().then(setRows).catch(() => setRows([]));
    api.continueWatching().then(setResume).catch(() => {});
  }, []);

  const hero = focused;

  return (
    <main className="home">
      <div className="backdrop" style={hero?.background ? { backgroundImage: `url(${hero.background})` } : undefined} />
      <div className="backdrop-shade" />

      <section className="hero">
        {hero ? (
          <>
            <h1>{hero.name}</h1>
            <p className="hero-meta">
              {[hero.releaseInfo, hero.imdbRating && `IMDb ${hero.imdbRating}`, hero.genres?.slice(0, 3).join(" · ")]
                .filter(Boolean)
                .join("  ·  ")}
            </p>
            {hero.description && <p className="hero-desc">{hero.description}</p>}
          </>
        ) : (
          <h1 className="hero-quiet">What are we watching?</h1>
        )}
      </section>

      <div className="shelves">
        {resume.length > 0 && (
          <section className="shelf">
            <h2>Continue Watching</h2>
            <div className="poster-row" data-row>
              {resume.map((p) => (
                <div key={p.videoId} className="resume-wrap">
                <button className="resume-card" data-focusable onClick={() => onResume(p)}>
                  <div className="resume-art" style={p.background ? { backgroundImage: `url(${p.background})` } : undefined}>
                    {!p.background && <span>{p.name}</span>}
                  </div>
                  <div className="resume-bar">
                    <div style={{ width: `${Math.min(100, (p.position / p.duration) * 100)}%` }} />
                  </div>
                  <div className="resume-text">
                    <b>{p.name}</b>
                    <span>{episodeLabel(p.season, p.episode) ?? `${Math.round((p.duration - p.position) / 60)} min left`}</span>
                  </div>
                </button>
                <button
                  className="resume-dismiss icon-btn small"
                  aria-label={`Remove ${p.name} from Continue Watching`}
                  onClick={() => {
                    setResume((list) => list.filter((x) => x.metaId !== p.metaId));
                    api.dismissContinue(p.metaId).catch(() => {});
                  }}
                >
                  <Close width={14} height={14} />
                </button>
                </div>
              ))}
            </div>
          </section>
        )}

        {rows?.map((row) => (
          <CatalogShelf
            key={`${row.addonUrl}|${row.kind}|${row.id}`}
            row={row}
            onOpen={(m) => onOpen(m.type, m.id, m)}
            onFocusItem={setFocused}
            onLoaded={(items) => setFocused((f) => f ?? items[0] ?? null)}
          />
        ))}

        {rows && rows.length === 0 && (
          <div className="empty">
            <h2>No catalogs yet</h2>
            <p>Add an addon that provides catalogs, such as Cinemeta, to fill Home.</p>
            <button className="btn primary" onClick={onAddons}>
              Manage addons
            </button>
          </div>
        )}
      </div>
    </main>
  );
}
