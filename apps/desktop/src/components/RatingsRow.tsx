import { openUrl } from "@tauri-apps/plugin-opener";
import { useEffect, useState } from "react";
import { api, type Rating } from "../lib/api";
import { Star } from "./icons";

interface Props {
  kind: string;
  id: string;
  /** The addon's IMDb rating, shown when there's no MDBList key. */
  fallbackImdb?: string | null;
}

const LABELS: Record<Rating["source"], string> = {
  letterboxd: "Letterboxd",
  tomatoes: "Tomatometer",
  popcorn: "Popcornmeter",
  imdb: "IMDb",
  metacritic: "Metacritic",
};

function display(r: Rating): string {
  if (r.max === 100) return r.source === "metacritic" ? String(Math.round(r.value)) : `${Math.round(r.value)}%`;
  return r.value.toFixed(1);
}

/** A small mark per source: plain shapes and colours, not their logos. */
function Mark({ r }: { r: Rating }) {
  switch (r.source) {
    case "tomatoes":
    case "popcorn":
      // Rotten Tomatoes' own threshold: 60% and up is fresh.
      return <span className={`mark dot ${r.value >= 60 ? "fresh" : "rotten"}`} />;
    case "metacritic":
      return <span className={`mark meta ${r.value >= 61 ? "good" : r.value >= 40 ? "mixed" : "bad"}`} />;
    case "letterboxd":
      return (
        <span className="mark trio">
          <i />
          <i />
          <i />
        </span>
      );
    default:
      return <Star className="mark star" width={12} height={12} />;
  }
}

const votes = (n: number | null) =>
  n == null ? "" : n >= 1e6 ? `${(n / 1e6).toFixed(1)}M votes` : n >= 1e3 ? `${Math.round(n / 1e3)}K votes` : `${n} votes`;

/**
 * Scores from Letterboxd, Rotten Tomatoes, IMDb and Metacritic, each linking
 * to the title's page there. Falls back to the addon's IMDb rating.
 */
export function RatingsRow({ kind, id, fallbackImdb }: Props) {
  const [ratings, setRatings] = useState<Rating[] | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let alive = true;
    setRatings(null);
    setError(null);
    api
      .ratings(kind, id)
      .then((r) => alive && setRatings(r ?? []))
      .catch((e) => {
        if (!alive) return;
        setRatings([]);
        setError(String(e));
      });
    return () => {
      alive = false;
    };
  }, [kind, id]);

  if (ratings && ratings.length > 0) {
    return (
      <div className="score-row" data-row>
        {ratings.map((r) => (
          <button
            key={r.source}
            className="score"
            data-focusable
            disabled={!r.url}
            onClick={() => r.url && openUrl(r.url).catch(() => {})}
            title={[`${LABELS[r.source]} · ${display(r)}${r.max === 10 || r.max === 5 ? ` / ${r.max}` : ""}`, votes(r.votes), r.url ? "Open page" : ""].filter(Boolean).join(" · ")}
          >
            <span className="score-value">
              <Mark r={r} />
              {display(r)}
            </span>
            <span className="score-label">
              {LABELS[r.source]}
              {r.certified && <em>{r.source === "tomatoes" ? "Certified" : "Verified"}</em>}
            </span>
          </button>
        ))}
      </div>
    );
  }
  // No key, nothing found, or still loading: the addon's score, if any.
  return (
    <>
      {fallbackImdb && (
        <p className="ratings">
          <span className="rating">
            <Star width={14} height={14} /> IMDb {fallbackImdb}
          </span>
        </p>
      )}
      {error && <p className="art-hint">Couldn't load ratings: {error}</p>}
    </>
  );
}
