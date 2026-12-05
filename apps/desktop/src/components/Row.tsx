import { useEffect, useRef, useState } from "react";
import { api, type CatalogRow } from "../lib/api";
import type { MetaPreview } from "../lib/player";

export function PosterCard({ item, onOpen, onFocus }: { item: MetaPreview; onOpen: () => void; onFocus?: () => void }) {
  return (
    <button className="poster" data-focusable onClick={onOpen} onFocus={onFocus} onMouseEnter={onFocus} title={item.name}>
      {item.poster ? <img src={item.poster} alt="" loading="lazy" draggable={false} /> : <span>{item.name}</span>}
    </button>
  );
}

export function SkeletonRow({ count = 8 }: { count?: number }) {
  return (
    <div className="poster-row">
      {Array.from({ length: count }, (_, i) => (
        <div key={i} className="poster skeleton" />
      ))}
    </div>
  );
}

interface Props {
  row: CatalogRow;
  onOpen: (item: MetaPreview) => void;
  onFocusItem?: (item: MetaPreview) => void;
  onLoaded?: (items: MetaPreview[]) => void;
}

/** One catalog as a shelf. Loads when it scrolls near the viewport. */
export function CatalogShelf({ row, onOpen, onFocusItem, onLoaded }: Props) {
  const ref = useRef<HTMLElement>(null);
  const [items, setItems] = useState<MetaPreview[] | null>(null);
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    let done = false;
    const io = new IntersectionObserver(
      (entries) => {
        if (done || !entries.some((e) => e.isIntersecting)) return;
        done = true;
        io.disconnect();
        api
          .catalog(row)
          .then((list) => {
            setItems(list);
            onLoaded?.(list);
          })
          .catch(() => setFailed(true));
      },
      { rootMargin: "600px 0px" },
    );
    io.observe(el);
    return () => io.disconnect();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [row]);

  if (failed || (items && items.length === 0)) return null;
  return (
    <section className="shelf" ref={ref}>
      <h2>
        {row.title}
        <span className="shelf-source">{row.addonName}</span>
      </h2>
      {items ? (
        <div className="poster-row" data-row>
          {items.map((m) => (
            <PosterCard key={m.id} item={m} onOpen={() => onOpen(m)} onFocus={() => onFocusItem?.(m)} />
          ))}
        </div>
      ) : (
        <SkeletonRow />
      )}
    </section>
  );
}
