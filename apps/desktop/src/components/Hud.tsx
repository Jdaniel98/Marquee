import { useEffect, useRef, useState } from "react";
import type { TorrentStats } from "../lib/api";
import { mbps, tooSlow, type PlayerState, type SpikeInfo } from "../lib/player";
import { formatRate } from "../lib/torrent";

/** Measures how often the webview itself paints, to check the UI layer holds 60 fps over video. */
function useUiFps(): number {
  const [fps, setFps] = useState(0);
  const frames = useRef(0);
  useEffect(() => {
    let raf = 0;
    let start = performance.now();
    const tick = (now: number) => {
      frames.current += 1;
      if (now - start >= 1000) {
        setFps(Math.round((frames.current * 1000) / (now - start)));
        frames.current = 0;
        start = now;
      }
      raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }, []);
  return fps;
}

const n = (v: number | null | undefined, digits = 0) => (v == null ? "–" : v.toFixed(digits));

export function Hud({
  state,
  info,
  blurStress,
  torrent,
}: {
  state: PlayerState;
  info: SpikeInfo | null;
  blurStress: boolean;
  torrent?: TorrentStats | null;
}) {
  const uiFps = useUiFps();
  const rows: [string, string, boolean?][] = [
    ["Mode", info?.mode ?? "–"],
    ["Render", `${state.quality || "–"} · ${info?.retina === false ? "1x" : "Retina"}`, state.quality.endsWith("(auto)")],
    ["Video", state.width ? `${state.width}×${state.height} ${state.videoCodec ?? ""}` : "–"],
    ["Transfer", `${state.gamma ?? "–"} / ${state.primaries ?? "–"}`, state.gamma === "pq" || state.gamma === "hlg"],
    ["Decoder", state.hwdec ? `hw · ${state.hwdec}` : "software", !state.hwdec],
    ["Video fps", n(state.videoFps, 2)],
    ["Render fps", info?.mode === "embedded" ? n(state.renderFps) : "n/a"],
    ["UI fps", String(uiFps), uiFps > 0 && uiFps < 55],
    ["Dropped", `${n(state.droppedFrames)} vo · ${n(state.decoderDroppedFrames)} dec`, (state.droppedFrames ?? 0) > 0],
    ["Cache", `${n(state.cacheAhead, 1)} s`],
    [
      "Network",
      `${n(mbps(state.netSpeed == null ? null : state.netSpeed * 8), 1)} Mbps · needs ${n(mbps(state.videoBitrate), 1)}`,
      tooSlow(state),
    ],
    ["Blur stress", blurStress ? "on" : "off"],
  ];
  if (torrent) {
    const pct = torrent.fileLen > 0 ? Math.round((torrent.downloaded / torrent.fileLen) * 100) : 0;
    rows.splice(
      rows.length - 1,
      0,
      ["Peers", `${torrent.peers} (${torrent.seeders} seeding)`, torrent.peers === 0],
      ["Torrent", `↓ ${formatRate(torrent.downloadSpeed)} · ↑ ${formatRate(torrent.uploadSpeed)} · ${pct}% of file`],
    );
  }
  return (
    <aside className="hud" aria-label="Playback stats">
      {rows.map(([k, v, warn]) => (
        <div key={k} className={warn ? "warn" : undefined}>
          <span>{k}</span>
          <b>{v}</b>
        </div>
      ))}
      <p>H stats · B blur stress · Space play · ← → seek</p>
    </aside>
  );
}
