import { open } from "@tauri-apps/plugin-dialog";
import { useEffect, useRef, useState, type FormEvent } from "react";
import { catalogTop, type MetaPreview, type SpikeInfo } from "../lib/player";
import { Folder, Link, Play } from "./icons";

/** Public test streams. 4K HDR files are opened from disk (see docs/spike.md). */
const PRESETS = [
  { label: "Tears of Steel", note: "1080p MP4", url: "https://commondatastorage.googleapis.com/gtv-videos-bucket/sample/TearsOfSteel.mp4" },
  { label: "Big Buck Bunny", note: "1080p MP4", url: "https://commondatastorage.googleapis.com/gtv-videos-bucket/sample/BigBuckBunny.mp4" },
  { label: "Sintel", note: "1080p MP4", url: "https://commondatastorage.googleapis.com/gtv-videos-bucket/sample/Sintel.mp4" },
  { label: "Mux HLS", note: "Adaptive", url: "https://test-streams.mux.dev/x36xhzz/x36xhzz.m3u8" },
];

const VIDEO_EXTENSIONS = ["mkv", "mp4", "m4v", "mov", "webm", "ts", "m2ts", "avi"];

interface Props {
  info: SpikeInfo | null;
  onPlay: (source: string, title: string) => void;
}

export function Library({ info, onPlay }: Props) {
  const [url, setUrl] = useState("");
  const [titles, setTitles] = useState<MetaPreview[] | null>(null);
  const [catalogError, setCatalogError] = useState<string | null>(null);
  const [focused, setFocused] = useState<MetaPreview | null>(null);
  const rowRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    catalogTop("movie")
      .then((t) => {
        setTitles(t);
        setFocused(t[0] ?? null);
      })
      .catch((e) => setCatalogError(String(e)));
  }, []);

  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (url.trim()) onPlay(url.trim(), url.trim().split("/").pop() ?? "Stream");
  };

  const openFile = async () => {
    const path = await open({ multiple: false, directory: false, filters: [{ name: "Video", extensions: VIDEO_EXTENSIONS }] });
    if (typeof path === "string") onPlay(path, path.split(/[\\/]/).pop() ?? "Local file");
  };

  // Arrow keys move focus along the poster row, like a TV remote.
  const onRowKey = (e: React.KeyboardEvent) => {
    if (e.key !== "ArrowLeft" && e.key !== "ArrowRight") return;
    const cards = Array.from(rowRef.current?.querySelectorAll<HTMLButtonElement>(".poster") ?? []);
    const i = cards.indexOf(document.activeElement as HTMLButtonElement);
    const next = cards[Math.min(cards.length - 1, Math.max(0, i + (e.key === "ArrowRight" ? 1 : -1)))];
    next?.focus();
    next?.scrollIntoView({ behavior: "smooth", inline: "center", block: "nearest" });
    e.preventDefault();
  };

  return (
    <main className="library">
      <div className="backdrop" style={focused?.background ? { backgroundImage: `url(${focused.background})` } : undefined} />
      <div className="backdrop-shade" />

      <section className="hero">
        <p className="eyebrow">Phase 0 · Playback spike</p>
        <h1>{focused?.name ?? "Marquee"}</h1>
        <p className="hero-meta">
          {focused
            ? [focused.releaseInfo, focused.imdbRating && `IMDb ${focused.imdbRating}`, focused.genres?.slice(0, 3).join(" · ")]
                .filter(Boolean)
                .join("  ·  ")
            : "Video under the interface, at full frame rate."}
        </p>

        <form className="source-bar" onSubmit={submit}>
          <Link className="source-icon" />
          <input
            value={url}
            onChange={(e) => setUrl(e.target.value)}
            placeholder="Paste a stream URL"
            spellCheck={false}
            autoComplete="off"
          />
          <button type="submit" className="btn primary" disabled={!url.trim() || !info?.ready}>
            <Play width={16} height={16} /> Play
          </button>
          <button type="button" className="btn" onClick={openFile} disabled={!info?.ready}>
            <Folder width={16} height={16} /> Open file
          </button>
        </form>

        <div className="presets">
          {PRESETS.map((p) => (
            <button key={p.url} className="chip" onClick={() => onPlay(p.url, p.label)} disabled={!info?.ready}>
              {p.label}
              <span>{p.note}</span>
            </button>
          ))}
        </div>
      </section>

      <section className="shelf">
        <h2>Popular on Cinemeta</h2>
        {catalogError && <p className="muted">Couldn't load the catalog: {catalogError}</p>}
        <div className="poster-row" ref={rowRef} onKeyDown={onRowKey}>
          {(titles ?? Array.from({ length: 8 }, () => null)).map((t, i) =>
            t ? (
              <button key={t.id} className="poster" onFocus={() => setFocused(t)} onMouseEnter={() => setFocused(t)} title={t.name}>
                {t.poster ? <img src={t.poster} alt="" loading="lazy" draggable={false} /> : <span>{t.name}</span>}
              </button>
            ) : (
              <div key={i} className="poster skeleton" />
            ),
          )}
        </div>
      </section>

      <footer className="status">
        {info ? (
          <>
            <span className={`dot ${info.ready ? "ok" : ""}`} />
            {info.ready ? "Player ready" : "Starting player"} · {info.mode} mode · {info.mpvVersion ?? "mpv"}
          </>
        ) : (
          "Connecting"
        )}
      </footer>
    </main>
  );
}
