import { useEffect, useState, type FormEvent } from "react";
import { Bookmark, Plus } from "../components/icons";
import { PosterCard } from "../components/Row";
import { api, type DiaryEntry, type Playlist, type SavedTitle } from "../lib/api";
import { Diary } from "./Diary";
import type { MetaPreview } from "../lib/player";

export function toPreview(t: SavedTitle): MetaPreview {
  return { id: t.metaId, type: t.kind, name: t.name, poster: t.poster, background: t.background, releaseInfo: t.releaseInfo };
}

export function Mosaic({ posters }: { posters: string[] }) {
  const cells = Array.from({ length: 4 }, (_, i) => posters[i] ?? null);
  return (
    <div className="mosaic">
      {cells.map((p, i) => (p ? <img key={i} src={p} alt="" draggable={false} /> : <span key={i} />))}
    </div>
  );
}

export type LibraryView = "saved" | "diary";

interface Props {
  view: LibraryView;
  onView: (view: LibraryView) => void;
  diaryVersion: number;
  onEditDiary: (entry: DiaryEntry) => void;
  onOpen: (kind: string, id: string, preview?: MetaPreview) => void;
  onOpenPlaylist: (id: number) => void;
}

export function Library({ view, onView, diaryVersion, onEditDiary, onOpen, onOpenPlaylist }: Props) {
  const [saved, setSaved] = useState<SavedTitle[] | null>(null);
  const [lists, setLists] = useState<Playlist[] | null>(null);
  const [creating, setCreating] = useState(false);
  const [name, setName] = useState("");
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    api.library().then(setSaved).catch((e) => setError(String(e)));
    api.playlists().then(setLists).catch((e) => setError(String(e)));
  }, []);

  const create = async (e: FormEvent) => {
    e.preventDefault();
    try {
      const p = await api.playlistCreate(name);
      setName("");
      setCreating(false);
      onOpenPlaylist(p.id);
    } catch (err) {
      setError(String(err));
    }
  };

  const header = (
    <div className="library-head">
      <div>
        <p className="eyebrow">Library</p>
        <h1 className="page-title">{view === "diary" ? "Diary" : "Your library"}</h1>
      </div>
      <div className="segmented wide" role="tablist" aria-label="Library view">
        <button role="tab" aria-selected={view === "saved"} className={view === "saved" ? "on" : ""} onClick={() => onView("saved")}>
          Saved
        </button>
        <button role="tab" aria-selected={view === "diary"} className={view === "diary" ? "on" : ""} onClick={() => onView("diary")}>
          Diary
        </button>
      </div>
    </div>
  );

  if (view === "diary") {
    return (
      <main className="page">
        {header}
        <Diary version={diaryVersion} onEdit={onEditDiary} onOpen={(kind, id) => onOpen(kind, id)} />
      </main>
    );
  }

  return (
    <main className="page">
      {header}
      {error && <p className="sheet-error">{error}</p>}

      <section className="shelf">
        <h2>My List</h2>
        {saved && saved.length === 0 ? (
          <div className="empty-inline">
            <Bookmark width={18} height={18} />
            <span>Save movies and shows with My List on their details page.</span>
          </div>
        ) : (
          <div className="poster-grid" data-row>
            {saved?.map((t) => (
              <PosterCard key={t.metaId} item={toPreview(t)} onOpen={() => onOpen(t.kind, t.metaId, toPreview(t))} />
            ))}
          </div>
        )}
      </section>

      <section className="shelf">
        <h2>Playlists</h2>
        <div className="playlist-grid" data-row>
          {lists?.map((p) => (
            <button key={p.id} className="playlist-card" data-focusable onClick={() => onOpenPlaylist(p.id)}>
              <Mosaic posters={p.posters} />
              <b>{p.name}</b>
              <span>
                {p.count} {p.count === 1 ? "title" : "titles"}
              </span>
            </button>
          ))}
          {creating ? (
            <form className="playlist-card new" onSubmit={create}>
              <div className="mosaic empty" />
              <input
                autoFocus
                value={name}
                onChange={(e) => setName(e.target.value)}
                placeholder="Playlist name"
                maxLength={80}
                aria-label="Playlist name"
                onKeyDown={(e) => e.key === "Escape" && setCreating(false)}
              />
              <div className="row-actions">
                <button type="submit" className="btn primary" disabled={!name.trim()}>
                  Create
                </button>
                <button type="button" className="btn" onClick={() => setCreating(false)}>
                  Cancel
                </button>
              </div>
            </form>
          ) : (
            <button className="playlist-card new" data-focusable onClick={() => setCreating(true)}>
              <div className="mosaic empty">
                <Plus width={28} height={28} />
              </div>
              <b>New playlist</b>
              <span>Curate titles to your taste</span>
            </button>
          )}
        </div>
      </section>
    </main>
  );
}
