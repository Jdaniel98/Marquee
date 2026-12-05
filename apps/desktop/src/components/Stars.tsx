import { useState } from "react";

const STAR = "M12 2.8l2.75 5.9 6.45.75-4.78 4.4 1.28 6.37L12 17.05l-5.7 3.17 1.28-6.37L2.8 9.45l6.45-.75z";

function Star({ fill, size }: { fill: 0 | 0.5 | 1; size: number }) {
  const id = `half-${size}`;
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" aria-hidden>
      {fill === 0.5 && (
        <defs>
          <linearGradient id={id}>
            <stop offset="50%" stopColor="currentColor" />
            <stop offset="50%" stopColor="transparent" />
          </linearGradient>
        </defs>
      )}
      <path
        d={STAR}
        fill={fill === 1 ? "currentColor" : fill === 0.5 ? `url(#${id})` : "none"}
        stroke="currentColor"
        strokeWidth={fill === 0 ? 1.4 : 0}
        strokeLinejoin="round"
        opacity={fill === 0 ? 0.35 : 1}
      />
    </svg>
  );
}

const fillFor = (halves: number, i: number): 0 | 0.5 | 1 => (halves >= (i + 1) * 2 ? 1 : halves === i * 2 + 1 ? 0.5 : 0);

/** A read-only rating in half-stars (1–10). */
export function StarRating({ value, size = 14 }: { value: number | null; size?: number }) {
  if (!value) return null;
  return (
    <span className="stars" aria-label={`${value / 2} out of 5 stars`}>
      {/* Only the stars given, Letterboxd-style: 3½ shows three and a half. */}
      {Array.from({ length: Math.ceil(value / 2) }, (_, i) => (
        <Star key={i} fill={fillFor(value, i)} size={size} />
      ))}
    </span>
  );
}

/**
 * Pick a rating by clicking a star: its left half gives a half star. Click
 * the current rating again to clear it. Arrow keys move by half a star.
 */
export function StarInput({ value, onChange, size = 28 }: { value: number | null; onChange: (v: number | null) => void; size?: number }) {
  const [hover, setHover] = useState<number | null>(null);
  const shown = hover ?? value ?? 0;
  const at = (e: React.MouseEvent<HTMLSpanElement>, i: number) => {
    const r = e.currentTarget.getBoundingClientRect();
    return i * 2 + (e.clientX - r.left < r.width / 2 ? 1 : 2);
  };
  return (
    <div
      className="stars input"
      role="slider"
      tabIndex={0}
      aria-label="Your rating"
      aria-valuemin={0}
      aria-valuemax={5}
      aria-valuenow={(value ?? 0) / 2}
      aria-valuetext={value ? `${value / 2} stars` : "Not rated"}
      onMouseLeave={() => setHover(null)}
      onKeyDown={(e) => {
        if (e.key === "ArrowRight" || e.key === "ArrowUp") {
          e.preventDefault();
          onChange(Math.min(10, (value ?? 0) + 1));
        } else if (e.key === "ArrowLeft" || e.key === "ArrowDown") {
          e.preventDefault();
          const v = (value ?? 0) - 1;
          onChange(v > 0 ? v : null);
        }
      }}
    >
      {Array.from({ length: 5 }, (_, i) => (
        <span
          key={i}
          className="star-hit"
          onMouseMove={(e) => setHover(at(e, i))}
          onClick={(e) => {
            const v = at(e, i);
            onChange(v === value ? null : v);
          }}
        >
          <Star fill={fillFor(shown, i)} size={size} />
        </span>
      ))}
    </div>
  );
}
