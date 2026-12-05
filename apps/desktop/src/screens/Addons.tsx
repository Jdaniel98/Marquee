import { useEffect, useState, type FormEvent } from "react";
import { ArrowDown, ArrowUp, Plus, Puzzle } from "../components/icons";
import { api, type InstalledAddon, type Rating, type SkipPrefs, type SubtitlePrefs, type TorrentPrefs } from "../lib/api";
import { COMMON_LANGUAGES, languageName } from "../lib/languages";

function resourceNames(a: InstalledAddon): string[] {
  const labels: Record<string, string> = { catalog: "Catalogs", meta: "Details", stream: "Streams", subtitles: "Subtitles" };
  return a.manifest.resources
    .map((r) => (typeof r === "string" ? r : r.name))
    .map((r) => labels[r])
    .filter(Boolean);
}

/** Skip Engine preferences. */
function PlaybackSettings() {
  const [prefs, setPrefs] = useState<SkipPrefs | null>(null);
  useEffect(() => {
    api.skipPrefs().then(setPrefs).catch(() => {});
  }, []);
  const toggle = (kind: keyof SkipPrefs) => {
    if (!prefs) return;
    const next = { ...prefs, [kind]: !prefs[kind] };
    setPrefs(next);
    api.setSkipPrefs(next).catch(() => setPrefs(prefs));
  };
  return (
    <section className="settings-section">
      <h2>Playback</h2>
      <p className="page-lede left">
        Marquee finds intros, recaps and credits from chapter markers in the file and from the community databases TheIntroDB
        and IntroDB. A Skip button appears during each; turn these on to skip without asking.
      </p>
      {(["intro", "recap"] as const).map((kind) => (
        <label key={kind} className="setting-row">
          <span>
            <b>Always skip {kind === "intro" ? "intros" : "recaps"}</b>
            <span className="muted"> · after a 3-second countdown you can cancel</span>
          </span>
          <span className="switch">
            <input type="checkbox" checked={prefs?.[kind] ?? false} disabled={!prefs} onChange={() => toggle(kind)} />
            <span />
          </span>
        </label>
      ))}
    </section>
  );
}

const SIZE_CHOICES: [string, number][] = [
  ["Small", 0.85],
  ["Medium", 1],
  ["Large", 1.25],
  ["Extra large", 1.5],
];

/** Subtitle language, size and look. Changes apply to the player at once. */
function SubtitleSettings() {
  const [prefs, setPrefs] = useState<SubtitlePrefs | null>(null);
  useEffect(() => {
    api.subtitlePrefs().then(setPrefs).catch(() => {});
  }, []);
  const update = (patch: Partial<SubtitlePrefs>) => {
    if (!prefs) return;
    const next = { ...prefs, ...patch };
    setPrefs(next);
    api.setSubtitlePrefs(next).catch(() => setPrefs(prefs));
  };
  const scale = prefs?.scale ?? 1;
  return (
    <section className="settings-section">
      <h2>Subtitles</h2>
      <p className="page-lede left">
        Press C while watching to turn subtitles on or off, and Z or X to move them earlier or later. Subtitles come from the
        video file first, then from any subtitles addon you install.
      </p>
      <div className="caption-preview" aria-hidden>
        <span className={prefs?.background ? "box" : undefined} style={{ fontSize: `${Math.round(22 * scale)}px` }}>
          The best stories start with a single frame.
        </span>
      </div>
      <label className="setting-row">
        <span>
          <b>Show subtitles automatically</b>
          <span className="muted"> · in your language, when available</span>
        </span>
        <span className="switch">
          <input
            type="checkbox"
            checked={prefs?.autoSubtitles ?? false}
            disabled={!prefs}
            onChange={() => update({ autoSubtitles: !prefs?.autoSubtitles })}
          />
          <span />
        </span>
      </label>
      <label className="setting-row">
        <b>Subtitle language</b>
        <select value={prefs?.language ?? "en"} disabled={!prefs} onChange={(e) => update({ language: e.target.value })}>
          {COMMON_LANGUAGES.map((l) => (
            <option key={l} value={l}>
              {languageName(l)}
            </option>
          ))}
        </select>
      </label>
      <label className="setting-row">
        <b>Audio language</b>
        <select
          value={prefs?.audioLanguage ?? ""}
          disabled={!prefs}
          onChange={(e) => update({ audioLanguage: e.target.value || null })}
        >
          <option value="">The video's default</option>
          {COMMON_LANGUAGES.map((l) => (
            <option key={l} value={l}>
              {languageName(l)}
            </option>
          ))}
        </select>
      </label>
      <div className="setting-row">
        <b>Size</b>
        <div className="segmented wide">
          {SIZE_CHOICES.map(([label, value]) => (
            <button
              key={label}
              className={Math.abs(scale - value) < 0.01 ? "on" : ""}
              disabled={!prefs}
              onClick={() => update({ scale: value })}
            >
              {label}
            </button>
          ))}
        </div>
      </div>
      <label className="setting-row">
        <span>
          <b>Background</b>
          <span className="muted"> · a dark box behind the text, easier to read on bright scenes</span>
        </span>
        <span className="switch">
          <input
            type="checkbox"
            checked={prefs?.background ?? false}
            disabled={!prefs}
            onChange={() => update({ background: !prefs?.background })}
          />
          <span />
        </span>
      </label>
    </section>
  );
}

interface ServiceKeyProps {
  title: string;
  lede: string;
  service: string;
  placeholder: string;
  connectedText: string;
  status: () => Promise<boolean>;
  /** Saves the key; may return a line describing what the check found. */
  setKey: (key: string) => Promise<string | void>;
  clearKey: () => Promise<void>;
  /** Checks the saved key again and describes the result. */
  test?: () => Promise<string>;
}

/**
 * A free API key for an outside service. The key is checked by the core
 * before it's saved, and never comes back to the webview.
 */
function ServiceKeySettings({ title, lede, service, placeholder, connectedText, status, setKey, clearKey, test }: ServiceKeyProps) {
  const [configured, setConfigured] = useState<boolean | null>(null);
  const [key, setKeyText] = useState("");
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<{ text: string; error: boolean } | null>(null);

  useEffect(() => {
    status().then(setConfigured).catch(() => setConfigured(false));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const save = async (e: FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setMessage(null);
    try {
      const found = await setKey(key);
      setKeyText("");
      setConfigured(true);
      setMessage({ text: found ? `${connectedText} ${found}` : connectedText, error: false });
    } catch (err) {
      setMessage({ text: String(err), error: true });
    } finally {
      setBusy(false);
    }
  };

  return (
    <section className="settings-section">
      <h2>{title}</h2>
      <p className="page-lede left">{lede}</p>
      {configured ? (
        <div className="row-actions">
          <span className="connected">
            <span className="dot ok" /> {service} connected
          </span>
          {test && (
            <button
              className="btn"
              disabled={busy}
              onClick={() => {
                setBusy(true);
                setMessage(null);
                test()
                  .then((text) => setMessage({ text, error: false }))
                  .catch((e) => setMessage({ text: String(e), error: true }))
                  .finally(() => setBusy(false));
              }}
            >
              {busy ? "Testing…" : "Test"}
            </button>
          )}
          <button
            className="btn"
            onClick={() =>
              clearKey()
                .then(() => {
                  setConfigured(false);
                  setMessage(null);
                })
                .catch((e) => setMessage({ text: String(e), error: true }))
            }
          >
            Remove key
          </button>
        </div>
      ) : (
        <form className="source-bar" onSubmit={save}>
          <input
            type="password"
            value={key}
            onChange={(e) => setKeyText(e.target.value)}
            placeholder={placeholder}
            autoComplete="off"
            spellCheck={false}
            aria-label={`${service} API key`}
          />
          <button type="submit" className="btn primary" disabled={!key.trim() || busy}>
            {busy ? "Checking…" : "Connect"}
          </button>
        </form>
      )}
      {message && <p className={message.error ? "sheet-error" : "ok-note"}>{message.text}</p>}
    </section>
  );
}

const RATING_NAMES: Record<Rating["source"], string> = {
  letterboxd: "Letterboxd",
  tomatoes: "Tomatometer",
  popcorn: "Popcornmeter",
  imdb: "IMDb",
  metacritic: "Metacritic",
};

const describeProbe = (ratings: Rating[]) =>
  `Test film, The Shawshank Redemption: ${ratings
    .map((r) => `${RATING_NAMES[r.source]} ${r.max === 100 ? Math.round(r.value) + (r.source === "metacritic" ? "" : "%") : r.value.toFixed(1)}`)
    .join(" · ")}.`;

/** Letterboxd, Rotten Tomatoes, IMDb and Metacritic scores, through MDBList. */
function RatingsSettings() {
  return (
    <ServiceKeySettings
      title="Ratings"
      lede="Letterboxd, Rotten Tomatoes, IMDb and Metacritic scores on details pages come from MDBList, which gathers them in one place. Sign in at mdblist.com (a Trakt account works), then copy your key from Preferences › API Access. The free key allows 1,000 lookups a day, and Marquee keeps scores for a few days so browsing doesn't use them up."
      service="MDBList"
      placeholder="MDBList API key"
      connectedText="Connected. Ratings will show on details pages."
      status={api.mdblistStatus}
      setKey={(key) => api.mdblistSetKey(key).then(describeProbe)}
      clearKey={api.mdblistClearKey}
      test={() => api.mdblistTest().then(describeProbe)}
    />
  );
}

const CACHE_CHOICES = [5, 10, 25, 50, 100];

const gb = (bytes: number) =>
  bytes >= 1024 ** 3 ? `${(bytes / 1024 ** 3).toFixed(1)} GB` : `${Math.round(bytes / 1024 ** 2)} MB`;

/** The torrent engine: off until turned on, with plain words about what it does. */
function TorrentSettings() {
  const [prefs, setPrefs] = useState<TorrentPrefs | null>(null);
  const [used, setUsed] = useState<number | null>(null);
  const [message, setMessage] = useState<string | null>(null);

  const refreshSize = () => api.torrentCacheSize().then(setUsed).catch(() => {});
  useEffect(() => {
    api.torrentPrefs().then(setPrefs).catch(() => {});
    refreshSize();
  }, []);

  const update = (patch: Partial<TorrentPrefs>) => {
    if (!prefs) return;
    const next = { ...prefs, ...patch };
    setPrefs(next);
    api.setTorrentPrefs(next).catch(() => setPrefs(prefs));
  };

  return (
    <section className="settings-section">
      <h2>Torrent streaming</h2>
      <p className="page-lede left">
        Play torrent sources from your addons. Marquee downloads only the file you pick, in the order you watch it, and
        starts playing once the first pieces arrive. While a torrent plays, other people sharing it can see your IP
        address, as with any torrent app. Only play things you have the right to watch.
      </p>
      <label className="setting-row">
        <span>
          <b>Play torrent sources</b>
          <span className="muted"> · shows them in the sources list</span>
        </span>
        <span className="switch">
          <input type="checkbox" checked={prefs?.enabled ?? false} disabled={!prefs} onChange={() => update({ enabled: !prefs?.enabled })} />
          <span />
        </span>
      </label>
      <label className="setting-row">
        <span>
          <b>Upload while watching</b>
          <span className="muted"> · shares pieces with others while the video is open, then stops</span>
        </span>
        <span className="switch">
          <input type="checkbox" checked={prefs?.upload ?? true} disabled={!prefs} onChange={() => update({ upload: !prefs?.upload })} />
          <span />
        </span>
      </label>
      <label className="setting-row">
        <span>
          <b>Cache size</b>
          <span className="muted"> · downloads are kept for rewatching; the oldest go first</span>
        </span>
        <select value={prefs?.cacheGb ?? 10} disabled={!prefs} onChange={(e) => update({ cacheGb: Number(e.target.value) })}>
          {CACHE_CHOICES.map((n) => (
            <option key={n} value={n}>
              {n} GB
            </option>
          ))}
        </select>
      </label>
      <div className="setting-row">
        <span>
          <b>Cached</b>
          <span className="muted"> · {used == null ? "…" : gb(used)}</span>
        </span>
        <button
          className="btn"
          disabled={!used}
          onClick={() =>
            api
              .torrentClearCache()
              .then((freed) => {
                setMessage(`Freed ${gb(freed)}.`);
                refreshSize();
              })
              .catch((e) => setMessage(String(e)))
          }
        >
          Clear cache
        </button>
      </div>
      {message && <p className="ok-note">{message}</p>}
    </section>
  );
}

/** TMDB key for full-resolution episode stills, runtimes and air dates. */
function ArtworkSettings() {
  return (
    <ServiceKeySettings
      title="Episode artwork"
      lede="Full-resolution episode stills, runtimes and air dates come from TMDB. Create a free account at themoviedb.org, then copy the API key or API read access token from Settings › API."
      service="TMDB"
      placeholder="TMDB API key or read access token"
      connectedText="Connected. Episode stills will load on details pages."
      status={api.tmdbStatus}
      setKey={api.tmdbSetKey}
      clearKey={api.tmdbClearKey}
    />
  );
}

export function Addons({ onChanged }: { onChanged: () => void }) {
  const [addons, setAddons] = useState<InstalledAddon[] | null>(null);
  const [url, setUrl] = useState("");
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<{ text: string; error: boolean } | null>(null);
  const [confirm, setConfirm] = useState<string | null>(null);

  const reload = () =>
    api
      .addons()
      .then(setAddons)
      .catch((e) => setMessage({ text: String(e), error: true }));

  useEffect(() => {
    reload();
  }, []);

  const changed = async (p: Promise<unknown>) => {
    try {
      await p;
      await reload();
      onChanged();
    } catch (e) {
      setMessage({ text: String(e), error: true });
    }
  };

  const install = async (e: FormEvent) => {
    e.preventDefault();
    if (!url.trim()) return;
    setBusy(true);
    setMessage(null);
    try {
      const a = await api.installAddon(url.trim());
      setMessage({ text: `Installed ${a.manifest.name}.`, error: false });
      setUrl("");
      await reload();
      onChanged();
    } catch (err) {
      setMessage({ text: String(err), error: true });
    } finally {
      setBusy(false);
    }
  };

  const move = (i: number, by: number) => {
    if (!addons) return;
    const next = [...addons];
    const [a] = next.splice(i, 1);
    next.splice(i + by, 0, a);
    setAddons(next);
    changed(api.reorderAddons(next.map((x) => x.url)));
  };

  return (
    <main className="page narrow">
      <p className="eyebrow">Addons</p>
      <h1 className="page-title">Your sources</h1>
      <p className="page-lede">
        Marquee works with Stremio-compatible addons. Addons are asked in this order: put the ones you trust most at the top.
      </p>

      <form className="source-bar" onSubmit={install}>
        <Plus className="source-icon" />
        <input
          value={url}
          onChange={(e) => setUrl(e.target.value)}
          placeholder="Paste an addon link (…/manifest.json or stremio://…)"
          spellCheck={false}
          autoComplete="off"
          aria-label="Addon link"
        />
        <button type="submit" className="btn primary" disabled={!url.trim() || busy}>
          {busy ? "Installing…" : "Install"}
        </button>
      </form>
      {message && <p className={message.error ? "sheet-error" : "ok-note"}>{message.text}</p>}

      <ul className="addon-list">
        {addons?.map((a, i) => (
          <li key={a.url} className={`addon ${a.enabled ? "" : "off"}`}>
            <div className="addon-logo">{a.manifest.logo ? <img src={a.manifest.logo} alt="" /> : <Puzzle />}</div>
            <div className="addon-info">
              <b>
                {a.manifest.name} <span className="muted">v{a.manifest.version}</span>
              </b>
              {a.manifest.description && <p>{a.manifest.description}</p>}
              <span className="badges">
                {resourceNames(a).map((r) => (
                  <em key={r} className="badge">
                    {r}
                  </em>
                ))}
              </span>
            </div>
            <div className="addon-actions">
              <label className="switch" title={a.enabled ? "Turn off" : "Turn on"}>
                <input type="checkbox" checked={a.enabled} onChange={(e) => changed(api.setAddonEnabled(a.url, e.target.checked))} aria-label={`${a.manifest.name} enabled`} />
                <span />
              </label>
              <button className="icon-btn" disabled={i === 0} onClick={() => move(i, -1)} aria-label="Move up">
                <ArrowUp width={18} height={18} />
              </button>
              <button className="icon-btn" disabled={i === addons.length - 1} onClick={() => move(i, 1)} aria-label="Move down">
                <ArrowDown width={18} height={18} />
              </button>
              {confirm === a.url ? (
                <button className="btn danger" onClick={() => changed(api.removeAddon(a.url)).then(() => setConfirm(null))}>
                  Remove
                </button>
              ) : (
                <button className="btn" onClick={() => setConfirm(a.url)}>
                  Remove…
                </button>
              )}
            </div>
          </li>
        ))}
      </ul>
      {addons?.length === 0 && <p className="muted">No addons installed.</p>}

      <PlaybackSettings />
      <SubtitleSettings />
      <TorrentSettings />
      <RatingsSettings />
      <ArtworkSettings />
    </main>
  );
}
