import { isShareable, shareBlock } from "../lib/airplay";
import { openUrl } from "@tauri-apps/plugin-opener";
import { useEffect, useMemo, useState } from "react";
import { api, formatSize, type AddonSubtitle, type PlayContext, type StreamGroup, type StreamItem } from "../lib/api";
import { Close, Play } from "./icons";

interface Props {
  kind: string;
  context: PlayContext;
  heading: string;
  onPlaying: (
    title: string,
    resumedAt: number | null,
    source: { bingeGroup: string | null; addonUrl: string; streamSubtitles: AddonSubtitle[]; torrent: boolean; shareable: boolean; shareBlock: string | null },
  ) => void;
  onClose: () => void;
}

function Badges({ item }: { item: StreamItem }) {
  const q = item.quality;
  const res = q.resolution === 2160 ? "4K" : q.resolution ? `${q.resolution}p` : null;
  const tags = [item.kind.kind === "torrent" ? "Torrent" : null, res, q.dolbyVision ? "Dolby Vision" : q.hdr ? "HDR" : null, q.codec?.toUpperCase(), q.atmos ? "Atmos" : null, formatSize(q.sizeBytes)];
  return (
    <span className="badges">
      {tags.filter(Boolean).map((t) => (
        <em key={t} className={t === "4K" || t === "HDR" || t === "Dolby Vision" ? "badge strong" : "badge"}>
          {t}
        </em>
      ))}
    </span>
  );
}

/** Lists sources from every addon as they answer, fastest first. */
export function SourcePicker({ kind, context, heading, onPlaying, onClose }: Props) {
  const [groups, setGroups] = useState<StreamGroup[]>([]);
  const [asked, setAsked] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [starting, setStarting] = useState<string | null>(null);

  useEffect(() => {
    let alive = true;
    setGroups([]);
    setAsked(null);
    api
      .streams(kind, context.videoId, (g) => alive && setGroups((prev) => [...prev, g]))
      .then((n) => alive && setAsked(n))
      .catch((e) => alive && setError(String(e)));
    return () => {
      alive = false;
    };
  }, [kind, context.videoId]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  // Keep the user's addon order, whatever order answers arrive in.
  const ordered = useMemo(() => [...groups].sort((a, b) => a.position - b.position), [groups]);
  const loading = asked === null && !error;
  const total = groups.reduce((n, g) => n + g.items.length, 0);
  const torrents = groups.reduce((n, g) => n + g.hiddenTorrents, 0);

  const choose = async (item: StreamItem, key: string, addonUrl: string) => {
    if (item.kind.kind === "external") {
      await openUrl(item.kind.url);
      return;
    }
    if (!item.playable) return;
    setStarting(key);
    setError(null);
    try {
      const { resumedAt } = await api.playItem(item, context);
      onPlaying(heading, resumedAt, {
        bingeGroup: item.bingeGroup,
        addonUrl,
        streamSubtitles: item.stream.subtitles ?? [],
        torrent: item.kind.kind === "torrent",
        shareable: isShareable(item),
        shareBlock: shareBlock(item),
      });
    } catch (e) {
      setError(String(e));
      setStarting(null);
    }
  };

  return (
    <div className="sheet-scrim" onClick={onClose}>
      <aside className="sheet" onClick={(e) => e.stopPropagation()} aria-label="Choose a source">
        <header className="sheet-head">
          <div>
            <p className="eyebrow">Sources</p>
            <h2>{heading}</h2>
          </div>
          <button className="icon-btn" onClick={onClose} aria-label="Close">
            <Close />
          </button>
        </header>

        <div className="sheet-body">
          {ordered.map((g) => (
            <section key={g.addonUrl} className="source-group">
              <h3>
                {g.addonName}
                {g.error ? <span className="muted"> · {g.error}</span> : <span className="muted"> · {g.items.length}</span>}
              </h3>
              <div data-row className="source-list">
                {g.items.map((item, i) => {
                  const key = `${g.addonUrl}#${i}`;
                  const usable = item.playable || item.kind.kind === "external";
                  return (
                    <button
                      key={key}
                      className="source"
                      data-focusable
                      disabled={!usable || starting !== null}
                      onClick={() => choose(item, key, g.addonUrl)}
                    >
                      <span className="source-main">
                        <b>{item.label}</b>
                        <Badges item={item} />
                      </span>
                      {item.details && <span className="source-details">{item.details}</span>}
                      <span className="source-action">
                        {starting === key ? (
                          <>
                            <span className="spinner small" />
                            {item.kind.kind === "torrent" && <span className="muted">Finding peers…</span>}
                          </>
                        ) : item.kind.kind === "external" ? (
                          "Open in browser"
                        ) : item.playable ? (
                          <Play width={16} height={16} />
                        ) : (
                          "Not supported"
                        )}
                      </span>
                    </button>
                  );
                })}
              </div>
            </section>
          ))}

          {loading && (
            <div className="sheet-note">
              <span className="spinner small" /> Asking your addons…
            </div>
          )}
          {!loading && total === 0 && !error && (
            <div className="sheet-note column">
              <b>No playable sources</b>
              <span>
                {asked === 0
                  ? "None of your addons provide streams for this. Install a stream addon from Addons."
                  : "Your addons didn't return anything Marquee can play."}
              </span>
            </div>
          )}
          {torrents > 0 && (
            <p className="sheet-foot">
              {torrents} torrent {torrents === 1 ? "result" : "results"} hidden. Turn on Torrent streaming in Addons to play them.
            </p>
          )}
          {error && <p className="sheet-error">{error}</p>}
        </div>
      </aside>
    </div>
  );
}
