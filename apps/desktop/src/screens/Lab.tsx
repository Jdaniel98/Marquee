import { open } from "@tauri-apps/plugin-dialog";
import { useState, type FormEvent } from "react";
import type { SpikeInfo } from "../lib/player";
import { Folder, Link, Play } from "../components/icons";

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

/** The Phase 0 playback lab: play any URL or file, with the stats overlay. */
export function Lab({ info, onPlay }: Props) {
  const [url, setUrl] = useState("");

  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (url.trim()) onPlay(url.trim(), url.trim().split("/").pop() ?? "Stream");
  };

  const openFile = async () => {
    const path = await open({ multiple: false, directory: false, filters: [{ name: "Video", extensions: VIDEO_EXTENSIONS }] });
    if (typeof path === "string") onPlay(path, path.split(/[\\/]/).pop() ?? "Local file");
  };

  return (
    <main className="page narrow">
      <p className="eyebrow">Playback lab</p>
      <h1 className="page-title">Test the player</h1>
      <p className="page-lede">Play any stream URL or local file with the stats overlay. Use this for the Phase 0 checks in docs/spike.md.</p>

      <form className="source-bar" onSubmit={submit}>
        <Link className="source-icon" />
        <input value={url} onChange={(e) => setUrl(e.target.value)} placeholder="Paste a stream URL" spellCheck={false} autoComplete="off" />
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

      <p className="status">
        {info ? (
          <>
            <span className={`dot ${info.ready ? "ok" : ""}`} />
            {info.ready ? "Player ready" : "Starting player"} · {info.mode} mode · {info.mpvVersion ?? "mpv"}
          </>
        ) : (
          "Connecting"
        )}
      </p>
    </main>
  );
}
