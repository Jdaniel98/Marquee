import { useEffect, useRef, useState } from "react";
import { airplay, type AirplayState } from "../lib/airplay";
import { formatTime } from "../lib/player";
import { AirplayIcon, Back10, Captions, Fwd10, Pause, Play } from "./icons";

interface Props {
  state: AirplayState;
  title: string;
  background: string | null | undefined;
  subtitlesOn: boolean;
  onSubtitles: () => void;
}

/** What the Mac shows while the TV plays. */
export function AirplayScreen({ state, title, background, subtitlesOn, onSubtitles }: Props) {
  const slot = useRef<HTMLSpanElement>(null);
  const [scrub, setScrub] = useState<number | null>(null);

  // Apple's picker sits in the corner, to switch TVs or come back here.
  useEffect(() => {
    const update = () => airplay.place(slot.current);
    const t = window.setTimeout(update, 50);
    window.addEventListener("resize", update);
    return () => {
      window.clearTimeout(t);
      window.removeEventListener("resize", update);
      airplay.place(null);
    };
  }, []);

  const dur = state.duration ?? 0;
  const pos = scrub ?? state.position ?? 0;
  const pct = dur > 0 ? (pos / dur) * 100 : 0;
  const seekBy = (d: number) => airplay.seek(Math.max(0, Math.min(dur || Infinity, (state.position ?? 0) + d)));

  return (
    <div className="airplay-screen">
      {background && <div className="airplay-backdrop" style={{ backgroundImage: `url(${background})` }} />}
      <div className="airplay-shade" />
      <span ref={slot} className="airplay-slot corner" title="Choose where to play" />
      <div className="airplay-center">
        <AirplayIcon width={44} height={44} />
        <p className="eyebrow">Playing on your TV</p>
        <h1>{title}</h1>
        <p className="muted">Use the Apple TV remote or the controls below. Stop AirPlay to keep watching here.</p>
      </div>
      <footer className="control-bar glass airplay-bar">
        <div className="timeline">
          <span className="time">{formatTime(pos)}</span>
          <div className="track">
            <div className="played" style={{ width: `${pct}%` }} />
            <input
              type="range"
              min={0}
              max={dur || 1}
              step={1}
              value={pos}
              disabled={!dur}
              onChange={(e) => setScrub(Number(e.target.value))}
              onPointerUp={() => {
                if (scrub != null) airplay.seek(scrub);
                setScrub(null);
              }}
              aria-label="Seek"
            />
          </div>
          <span className="time">-{formatTime(Math.max(0, dur - pos))}</span>
        </div>
        <div className="buttons">
          <div className="group" />
          <div className="group center">
            <button className="icon-btn" onClick={() => seekBy(-10)} aria-label="Back 10 seconds">
              <Back10 width={24} height={24} />
            </button>
            <button
              className="icon-btn big"
              onClick={() => (state.paused ? airplay.play() : airplay.pause())}
              aria-label={state.paused ? "Play" : "Pause"}
            >
              {state.paused ? <Play width={28} height={28} /> : <Pause width={28} height={28} />}
            </button>
            <button className="icon-btn" onClick={() => seekBy(10)} aria-label="Forward 10 seconds">
              <Fwd10 width={24} height={24} />
            </button>
          </div>
          <div className="group right">
            <button
              className={`icon-btn ${subtitlesOn ? "on" : ""}`}
              onClick={onSubtitles}
              aria-label="Subtitles on the TV"
              title="Subtitles on the TV (C)"
            >
              <Captions on={subtitlesOn} />
            </button>
            <button className="btn" onClick={() => airplay.stop()}>
              Stop AirPlay
            </button>
          </div>
        </div>
      </footer>
    </div>
  );
}
