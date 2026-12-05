import { useEffect, useRef, useState } from "react";
import { Search as SearchIcon } from "../components/icons";
import { PosterCard, SkeletonRow } from "../components/Row";
import { api, type CatalogRow } from "../lib/api";
import type { MetaPreview } from "../lib/player";

export function Search({ onOpen }: { onOpen: (kind: string, id: string, preview?: MetaPreview) => void }) {
  const [query, setQuery] = useState("");
  const [results, setResults] = useState<{ row: CatalogRow; items: MetaPreview[] }[] | null>(null);
  const [loading, setLoading] = useState(false);
  const seq = useRef(0);

  useEffect(() => {
    const q = query.trim();
    if (q.length < 2) {
      setResults(null);
      return;
    }
    const n = ++seq.current;
    setLoading(true);
    const t = setTimeout(() => {
      api
        .search(q)
        .then((r) => n === seq.current && setResults(r))
        .catch(() => n === seq.current && setResults([]))
        .finally(() => n === seq.current && setLoading(false));
    }, 350);
    return () => clearTimeout(t);
  }, [query]);

  return (
    <main className="page">
      <form className="search-bar" onSubmit={(e) => e.preventDefault()}>
        <SearchIcon width={22} height={22} />
        <input
          autoFocus
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          placeholder="Movies, series…"
          spellCheck={false}
          autoComplete="off"
          aria-label="Search"
        />
      </form>

      {loading && !results && <SkeletonRow />}
      {results?.map(({ row, items }) => (
        <section key={`${row.addonUrl}|${row.kind}|${row.id}`} className="shelf">
          <h2>{row.title}</h2>
          <div className="poster-row" data-row>
            {items.map((m) => (
              <PosterCard key={m.id} item={m} onOpen={() => onOpen(m.type, m.id, m)} />
            ))}
          </div>
        </section>
      ))}
      {results && results.length === 0 && !loading && <p className="muted center">Nothing found for “{query.trim()}”.</p>}
    </main>
  );
}
