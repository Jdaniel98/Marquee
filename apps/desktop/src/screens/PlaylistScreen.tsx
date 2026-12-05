import { useEffect, useState, type FormEvent } from "react";
import { Chevron, ChevronRight, Close, Pencil, Trash } from "../components/icons";
import { api, type Playlist, type SavedTitle } from "../lib/api";
import type { MetaPreview } from "../lib/player";
import { Mosaic, toPreview } from "./Library";

interface Props {
  id: number;
  onOpen: (kind: string, id: string, preview?: MetaPreview) => void;
  onDeleted: () => void;
}

export function PlaylistScreen({ id, onOpen, onDeleted }: Props) {
  const [playlist, setPlaylist] = useState<Playlist | null>(null);
  const [items, setItems] = useState<SavedTitle[]>([]);
  const [editing, setEditing] = useState(false);
  const [name, setName] = useState("");
  const [description, setDescription] = useState("");
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const load = () =>
    api
      .playlist(id)
      .then(({ playlist, items }) => {
        setPlaylist(playlist);
        setItems(items);
      })
      .catch((e) => setError(String(e)));

  useEffect(() => {
    load();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [id]);

  const startEdit = () => {
    if (!playlist) return;
    setName(playlist.name);
    setDescription(playlist.description ?? "");
    setEditing(true);
  };

  const save = async (e: FormEvent) => {
    e.preventDefault();
    try {
      await api.playlistUpdate(id, name, description);
      setEditing(false);
      load();
    } catch (err) {
      setError(String(err));
    }
  };

  const move = (i: number, by: number) => {
    const next = [...items];
    const [it] = next.splice(i, 1);
    next.splice(i + by, 0, it);
    setItems(next);
    api.playlistReorder(id, next.map((t) => t.metaId)).catch((e) => setError(String(e)));
  };

  const remove = (metaId: string) => {
    setItems((list) => list.filter((t) => t.metaId !== metaId));
    api.playlistRemove(id, metaId).catch((e) => setError(String(e)));
  };

  const del = async () => {
    try {
      await api.playlistDelete(id);
      onDeleted();
    } catch (e) {
      setError(String(e));
    }
  };

  return (
    <main className="page">
      <header className="playlist-head">
        <Mosaic posters={items.slice(0, 4).flatMap((t) => (t.poster ? [t.poster] : []))} />
        <div className="playlist-head-text">
          <p className="eyebrow">Playlist</p>
          {editing ? (
            <form className="edit-form" onSubmit={save}>
              <input value={name} onChange={(e) => setName(e.target.value)} maxLength={80} aria-label="Name" autoFocus />
              <textarea
                value={description}
                onChange={(e) => setDescription(e.target.value)}
                maxLength={500}
                rows={2}
                placeholder="Add a description"
                aria-label="Description"
              />
              <div className="row-actions">
                <button type="submit" className="btn primary" disabled={!name.trim()}>
                  Save
                </button>
                <button type="button" className="btn" onClick={() => setEditing(false)}>
                  Cancel
                </button>
              </div>
            </form>
          ) : (
            <>
              <h1 className="page-title">{playlist?.name ?? " "}</h1>
              {playlist?.description && <p className="page-lede left">{playlist.description}</p>}
              <p className="muted">
                {items.length} {items.length === 1 ? "title" : "titles"}
              </p>
              <div className="row-actions">
                <button className="btn" onClick={startEdit}>
                  <Pencil width={16} height={16} /> Edit
                </button>
                {confirmDelete ? (
                  <>
                    <button className="btn danger" onClick={del}>
                      Delete playlist
                    </button>
                    <button className="btn" onClick={() => setConfirmDelete(false)}>
                      Keep it
                    </button>
                  </>
                ) : (
                  <button className="btn" onClick={() => setConfirmDelete(true)}>
                    <Trash width={16} height={16} /> Delete…
                  </button>
                )}
              </div>
            </>
          )}
          {error && <p className="sheet-error">{error}</p>}
        </div>
      </header>

      {items.length === 0 ? (
        <p className="muted">Add titles from their details page with the playlist button.</p>
      ) : (
        <div className="poster-grid editable" data-row>
          {items.map((t, i) => (
            <div key={t.metaId} className="editable-item">
              <button className="poster" data-focusable onClick={() => onOpen(t.kind, t.metaId, toPreview(t))} title={t.name}>
                {t.poster ? <img src={t.poster} alt="" loading="lazy" draggable={false} /> : <span>{t.name}</span>}
              </button>
              <div className="item-tools glass">
                <button className="icon-btn small" disabled={i === 0} onClick={() => move(i, -1)} aria-label={`Move ${t.name} earlier`}>
                  <Chevron width={16} height={16} />
                </button>
                <button className="icon-btn small" onClick={() => remove(t.metaId)} aria-label={`Remove ${t.name}`}>
                  <Close width={16} height={16} />
                </button>
                <button
                  className="icon-btn small"
                  disabled={i === items.length - 1}
                  onClick={() => move(i, 1)}
                  aria-label={`Move ${t.name} later`}
                >
                  <ChevronRight width={16} height={16} />
                </button>
              </div>
            </div>
          ))}
        </div>
      )}
    </main>
  );
}
