import { useEffect, useState } from "react";
import { api, type TorrentStats } from "./api";

/** Polls the engine once a second while a torrent plays. */
export function useTorrentStats(active: boolean): TorrentStats | null {
  const [stats, setStats] = useState<TorrentStats | null>(null);
  useEffect(() => {
    if (!active) {
      setStats(null);
      return;
    }
    let alive = true;
    const tick = () =>
      api
        .torrentStats()
        .then((s) => alive && setStats(s))
        .catch(() => {});
    tick();
    const id = window.setInterval(tick, 1000);
    return () => {
      alive = false;
      window.clearInterval(id);
    };
  }, [active]);
  return stats;
}

export function formatRate(bytesPerSecond: number): string {
  if (bytesPerSecond >= 1024 * 1024) return `${(bytesPerSecond / 1024 / 1024).toFixed(1)} MB/s`;
  if (bytesPerSecond >= 1024) return `${Math.round(bytesPerSecond / 1024)} KB/s`;
  return `${bytesPerSecond} B/s`;
}

/** "12 peers · 3.4 MB/s", or what the engine is doing before that. */
export function torrentLine(s: TorrentStats): string {
  if (s.finished) return "Downloaded";
  if (s.peers === 0) return "Finding peers…";
  return `${s.peers} ${s.peers === 1 ? "peer" : "peers"} · ${formatRate(s.downloadSpeed)}`;
}
