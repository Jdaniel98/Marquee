import type { Segment, SkipPrefs } from "../lib/api";
import { AUTO_SKIP_SECS, SKIP_LABEL } from "../lib/skip";
import { ChevronRight } from "./icons";

interface Props {
  segment: Segment;
  countdown: number | null;
  prefs: SkipPrefs;
  onSkip: () => void;
  onWatch: () => void;
  onToggleAlways: (kind: "intro" | "recap") => void;
}

/** Apple TV-style skip control: one clear button, plus "always" for intros and recaps. */
export function SkipButton({ segment, countdown, prefs, onSkip, onWatch, onToggleAlways }: Props) {
  const canAlways = segment.kind === "intro" || segment.kind === "recap";
  const always = canAlways && prefs[segment.kind as "intro" | "recap"];
  const fill = countdown !== null ? 1 - countdown / AUTO_SKIP_SECS : 0;

  return (
    <div className="skip" role="group" aria-label="Skip">
      <button className="skip-btn" onClick={onSkip} autoFocus>
        {countdown !== null && <span className="skip-fill" style={{ transform: `scaleX(${fill})` }} aria-hidden />}
        <span className="skip-label">
          {countdown !== null ? `${SKIP_LABEL[segment.kind]} in ${Math.ceil(countdown)}` : SKIP_LABEL[segment.kind]}
        </span>
        <ChevronRight width={18} height={18} />
      </button>
      {countdown !== null ? (
        <button className="skip-secondary" onClick={onWatch}>
          Watch {segment.kind}
        </button>
      ) : (
        canAlways && (
          <label className="skip-always">
            <span className="switch small">
              <input type="checkbox" checked={always} onChange={() => onToggleAlways(segment.kind as "intro" | "recap")} />
              <span />
            </span>
            Always skip {segment.kind === "intro" ? "intros" : "recaps"}
          </label>
        )
      )}
    </div>
  );
}
