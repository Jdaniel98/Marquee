import { useEffect, useRef, useState, type FormEvent } from "react";
import { api, type Memberships, type Playlist, type TitleRef } from "../lib/api";
import { Check, ListPlus, Plus } from "./icons";

/** My List toggle and the Add to playlist menu, for a details page. */
export function SaveControls({ title }: { title: TitleRef }) {
  const [m, setM] = useState<Memberships>({ inLibrary: false, playlistIds: [] });
  const [menu, setMenu] = useState(false);
  const [lists, setLists] = useState<Playlist[]>([]);
  const [newName, setNewName] = useState("");
  const [error, setError] = useState<string | null>(null);
  const wrap = useRef<HTMLDivElement>(null);

  useEffect(() => {
    api.memberships(title.metaId).then(setM).catch(() => {});
  }, [title.metaId]);

  useEffect(() => {
    if (!menu) return;
    api.playlists().then(setLists).catch((e) => setError(String(e)));
    const close = (e: MouseEvent) => {
      if (!wrap.current?.contains(e.target as Node)) setMenu(false);
    };
    const esc = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        setMenu(false);
      }
    };
    document.addEventListener("mousedown", close);
    window.addEventListener("keydown", esc, true);
    return () => {
      document.removeEventListener("mousedown", close);
      window.removeEventListener("keydown", esc, true);
    };
  }, [menu]);

  const toggleLibrary = async () => {
    const next = !m.inLibrary;
    setM((s) => ({ ...s, inLibrary: next }));
    try {
      if (next) await api.libraryAdd(title);
      else await api.libraryRemove(title.metaId);
    } catch (e) {
      setM((s) => ({ ...s, inLibrary: !next }));
      setError(String(e));
    }
  };

  const togglePlaylist = async (id: number) => {
    const has = m.playlistIds.includes(id);
    setM((s) => ({ ...s, playlistIds: has ? s.playlistIds.filter((x) => x !== id) : [...s.playlistIds, id] }));
    try {
      if (has) await api.playlistRemove(id, title.metaId);
      else await api.playlistAdd(id, title);
    } catch (e) {
      setError(String(e));
      api.memberships(title.metaId).then(setM).catch(() => {});
    }
  };

  const createAndAdd = async (e: FormEvent) => {
    e.preventDefault();
    try {
      const p = await api.playlistCreate(newName);
      await api.playlistAdd(p.id, title);
      setNewName("");
      setLists((l) => [p, ...l]);
      setM((s) => ({ ...s, playlistIds: [...s.playlistIds, p.id] }));
    } catch (err) {
      setError(String(err));
    }
  };

  return (
    <div className="save-controls" ref={wrap}>
      <button className={`btn big ${m.inLibrary ? "on" : ""}`} data-focusable onClick={toggleLibrary} aria-pressed={m.inLibrary}>
        {m.inLibrary ? <Check width={18} height={18} /> : <Plus width={18} height={18} />} My List
      </button>
      <button
        className={`btn big icon-only ${m.playlistIds.length ? "on" : ""}`}
        data-focusable
        onClick={() => setMenu((v) => !v)}
        aria-label="Add to playlist"
        aria-expanded={menu}
      >
        <ListPlus width={20} height={20} />
      </button>
      {menu && (
        <div className="menu glass" role="menu">
          <p className="eyebrow">Add to playlist</p>
          {lists.map((p) => {
            const on = m.playlistIds.includes(p.id);
            return (
              <button key={p.id} role="menuitemcheckbox" aria-checked={on} className="menu-item" onClick={() => togglePlaylist(p.id)}>
                <span className={`check ${on ? "on" : ""}`}>{on && <Check width={14} height={14} />}</span>
                <span className="menu-label">{p.name}</span>
                <span className="muted">{p.count}</span>
              </button>
            );
          })}
          <form className="menu-new" onSubmit={createAndAdd}>
            <input value={newName} onChange={(e) => setNewName(e.target.value)} placeholder="New playlist" maxLength={80} aria-label="New playlist name" />
            <button type="submit" className="btn" disabled={!newName.trim()}>
              Add
            </button>
          </form>
          {error && <p className="sheet-error">{error}</p>}
        </div>
      )}
    </div>
  );
}
