import { useMemo, useState } from "react";
import { baseLang, languageName } from "../lib/languages";
import { trackLabel, type Subtitles } from "../lib/subtitles";
import { Check } from "./icons";

interface Props {
  subs: Subtitles;
  onClose: () => void;
}

const SIZES: [string, number][] = [
  ["S", 0.85],
  ["M", 1],
  ["L", 1.25],
  ["XL", 1.5],
];

/** Subtitle and audio choices, opened from the CC button. */
export function TracksPanel({ subs, onClose }: Props) {
  const [moreOpen, setMoreOpen] = useState(false);
  const want = baseLang(subs.prefs?.language ?? "en");

  // Addon subtitles in the preferred language first; the rest folded away,
  // grouped by language, because popular titles can have hundreds.
  const { preferred, others } = useMemo(() => {
    const preferred = subs.addonSubs.filter((s) => baseLang(s.lang) === want);
    const byLang = new Map<string, typeof subs.addonSubs>();
    for (const s of subs.addonSubs) {
      if (baseLang(s.lang) === want) continue;
      const name = languageName(s.lang);
      byLang.set(name, [...(byLang.get(name) ?? []), s]);
    }
    const others = [...byLang.entries()].sort(([a], [b]) => a.localeCompare(b));
    return { preferred, others };
  }, [subs.addonSubs, want]);

  const offSelected = !subs.activeTrack;
  const addonRow = (s: (typeof subs.addonSubs)[number], key: string) => {
    const on = subs.activeUrl === s.url;
    const busy = subs.pendingUrl === s.url;
    return (
      <button key={key} className={`track-row ${on ? "on" : ""}`} onClick={() => subs.selectAddon(s).catch(() => {})}>
        <span className="tick">{on ? <Check /> : busy ? <span className="spinner small" /> : null}</span>
        <span className="track-name">{languageName(s.lang)}</span>
        <span className="track-detail">{s.addonName}</span>
      </button>
    );
  };

  return (
    <div className="tracks-scrim" onClick={onClose}>
      <aside className="tracks-panel glass" onClick={(e) => e.stopPropagation()} aria-label="Subtitles and audio">
        <section className="tracks-col">
          <h3>Subtitles</h3>
          <div className="tracks-list">
            <button className={`track-row ${offSelected ? "on" : ""}`} onClick={() => subs.selectTrack(null)}>
              <span className="tick">{offSelected ? <Check /> : null}</span>
              <span className="track-name">Off</span>
            </button>
            {subs.fileTracks.map((t) => {
              const { name, detail } = trackLabel(t);
              return (
                <button key={`t${t.id}`} className={`track-row ${t.selected ? "on" : ""}`} onClick={() => subs.selectTrack(t.id)}>
                  <span className="tick">{t.selected ? <Check /> : null}</span>
                  <span className="track-name">{name}</span>
                  <span className="track-detail" title={detail || undefined}>{detail || (t.external ? "External file" : "In the video")}</span>
                </button>
              );
            })}

            {(preferred.length > 0 || others.length > 0 || subs.loadingAddonSubs) && (
              <p className="tracks-sub">
                From addons
                {subs.loadingAddonSubs && <span className="spinner small" />}
              </p>
            )}
            {preferred.map((s, i) => addonRow(s, `p${i}`))}
            {others.length > 0 && (
              <button className="track-row more" onClick={() => setMoreOpen((v) => !v)}>
                <span className="tick" />
                <span className="track-name">{moreOpen ? "Fewer languages" : "More languages"}</span>
                <span className="track-detail">{others.reduce((n, [, l]) => n + l.length, 0)}</span>
              </button>
            )}
            {moreOpen && others.flatMap(([, list]) => list.map((s, i) => addonRow(s, `o${s.url}${i}`)))}
            {!subs.loadingAddonSubs && subs.fileTracks.length === 0 && subs.addonSubs.length === 0 && (
              <p className="tracks-empty">No subtitles for this video. Install a subtitles addon to get more.</p>
            )}
          </div>

          <div className="tracks-tools">
            <div className="stepper" aria-label="Subtitle delay">
              <button onClick={() => subs.nudgeDelay(-0.1)} aria-label="Show subtitles earlier">−</button>
              <button className="value" onClick={subs.resetDelay} title="Reset delay">
                {subs.delay > 0 ? "+" : ""}
                {subs.delay.toFixed(1)} s
              </button>
              <button onClick={() => subs.nudgeDelay(0.1)} aria-label="Show subtitles later">+</button>
            </div>
            <div className="segmented" aria-label="Subtitle size">
              {SIZES.map(([label, scale]) => (
                <button
                  key={label}
                  className={Math.abs((subs.prefs?.scale ?? 1) - scale) < 0.01 ? "on" : ""}
                  disabled={!subs.prefs}
                  onClick={() => subs.prefs && subs.savePrefs({ ...subs.prefs, scale })}
                >
                  {label}
                </button>
              ))}
            </div>
          </div>
        </section>

        {subs.audioTracks.length > 0 && (
          <section className="tracks-col narrow">
            <h3>Audio</h3>
            <div className="tracks-list">
              {subs.audioTracks.map((t) => {
                const { name, detail } = trackLabel(t);
                return (
                  <button key={`a${t.id}`} className={`track-row ${t.selected ? "on" : ""}`} onClick={() => subs.selectAudio(t.id)}>
                    <span className="tick">{t.selected ? <Check /> : null}</span>
                    <span className="track-name">{t.lang ? name : t.title || `Track ${t.id}`}</span>
                    <span className="track-detail" title={detail || undefined}>{detail}</span>
                  </button>
                );
              })}
            </div>
          </section>
        )}
      </aside>
    </div>
  );
}
