import type { SVGProps } from "react";

type P = SVGProps<SVGSVGElement>;

const base = (props: P) => ({
  width: 20,
  height: 20,
  viewBox: "0 0 24 24",
  fill: "none",
  stroke: "currentColor",
  strokeWidth: 1.8,
  strokeLinecap: "round" as const,
  strokeLinejoin: "round" as const,
  "aria-hidden": true,
  ...props,
});

export const Play = (p: P) => (
  <svg {...base(p)}>
    <path d="M7 4.5v15l12-7.5z" fill="currentColor" stroke="none" />
  </svg>
);
export const Pause = (p: P) => (
  <svg {...base(p)}>
    <rect x="6" y="4.5" width="4" height="15" rx="1.2" fill="currentColor" stroke="none" />
    <rect x="14" y="4.5" width="4" height="15" rx="1.2" fill="currentColor" stroke="none" />
  </svg>
);
export const Back10 = (p: P) => (
  <svg {...base(p)}>
    <path d="M3.5 12a8.5 8.5 0 1 0 2.6-6.1" />
    <path d="M3 3.5v4h4" />
    <text x="12" y="15.6" fontSize="7.5" textAnchor="middle" fill="currentColor" stroke="none" fontWeight="600">10</text>
  </svg>
);
export const Fwd10 = (p: P) => (
  <svg {...base(p)}>
    <path d="M20.5 12a8.5 8.5 0 1 1-2.6-6.1" />
    <path d="M21 3.5v4h-4" />
    <text x="12" y="15.6" fontSize="7.5" textAnchor="middle" fill="currentColor" stroke="none" fontWeight="600">10</text>
  </svg>
);
export const Volume = (p: P & { muted?: boolean }) => {
  const { muted, ...rest } = p;
  return (
    <svg {...base(rest)}>
      <path d="M4 9.5h3.5L12 5.5v13l-4.5-4H4z" fill="currentColor" stroke="none" />
      {muted ? <path d="M16 9.5l5 5M21 9.5l-5 5" /> : <path d="M16 9a4.5 4.5 0 0 1 0 6M18.5 6.5a8 8 0 0 1 0 11" />}
    </svg>
  );
};
export const Expand = (p: P) => (
  <svg {...base(p)}>
    <path d="M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5" />
  </svg>
);
export const Chevron = (p: P) => (
  <svg {...base(p)}>
    <path d="M15 5l-7 7 7 7" />
  </svg>
);
export const Gauge = (p: P) => (
  <svg {...base(p)}>
    <path d="M4.5 17a8.5 8.5 0 1 1 15 0" />
    <path d="M12 13l4-4" />
  </svg>
);
export const Folder = (p: P) => (
  <svg {...base(p)}>
    <path d="M3.5 7.5a2 2 0 0 1 2-2h4l2 2h7a2 2 0 0 1 2 2v7.5a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2z" />
  </svg>
);
export const Link = (p: P) => (
  <svg {...base(p)}>
    <path d="M10 14a4 4 0 0 0 5.7 0l3-3a4 4 0 0 0-5.7-5.7l-1 1" />
    <path d="M14 10a4 4 0 0 0-5.7 0l-3 3a4 4 0 0 0 5.7 5.7l1-1" />
  </svg>
);
export const Search = (p: P) => (
  <svg {...base(p)}>
    <circle cx="11" cy="11" r="6.5" />
    <path d="M16 16l4.5 4.5" />
  </svg>
);
export const Puzzle = (p: P) => (
  <svg {...base(p)}>
    <path d="M9 4.5h4v2a1.5 1.5 0 0 0 3 0v-2h3.5V9h-2a1.5 1.5 0 0 0 0 3h2v7.5H15v-2a1.5 1.5 0 0 0-3 0v2H4.5V15h2a1.5 1.5 0 0 0 0-3h-2V4.5z" />
  </svg>
);
export const Home = (p: P) => (
  <svg {...base(p)}>
    <path d="M4 11l8-6.5 8 6.5V20h-5v-5.5h-6V20H4z" />
  </svg>
);
export const Beaker = (p: P) => (
  <svg {...base(p)}>
    <path d="M9.5 4h5M10 4v5.5L5 18.5A1.5 1.5 0 0 0 6.3 20.7h11.4a1.5 1.5 0 0 0 1.3-2.2L14 9.5V4" />
  </svg>
);
export const Close = (p: P) => (
  <svg {...base(p)}>
    <path d="M6 6l12 12M18 6L6 18" />
  </svg>
);
export const ArrowUp = (p: P) => (
  <svg {...base(p)}>
    <path d="M12 19V5M6 11l6-6 6 6" />
  </svg>
);
export const ArrowDown = (p: P) => (
  <svg {...base(p)}>
    <path d="M12 5v14M6 13l6 6 6-6" />
  </svg>
);
export const Plus = (p: P) => (
  <svg {...base(p)}>
    <path d="M12 5v14M5 12h14" />
  </svg>
);
export const Star = (p: P) => (
  <svg {...base(p)}>
    <path d="M12 4l2.4 5 5.4.7-4 3.7 1 5.4L12 16.3 7.2 18.8l1-5.4-4-3.7 5.4-.7z" fill="currentColor" stroke="none" />
  </svg>
);
export const Check = (p: P) => (
  <svg {...base(p)}>
    <path d="M5 12.5l4.5 4.5L19 7.5" />
  </svg>
);
export const Bookmark = (p: P) => (
  <svg {...base(p)}>
    <path d="M7 4.5h10v15l-5-3.5-5 3.5z" />
  </svg>
);
export const ListPlus = (p: P) => (
  <svg {...base(p)}>
    <path d="M4 7h11M4 12h11M4 17h7M18 14v6M15 17h6" />
  </svg>
);
export const ChevronRight = (p: P) => (
  <svg {...base(p)}>
    <path d="M9 5l7 7-7 7" />
  </svg>
);
export const Trash = (p: P) => (
  <svg {...base(p)}>
    <path d="M5 7h14M10 7V5h4v2M7 7l1 12.5h8L17 7" />
  </svg>
);
export const Pencil = (p: P) => (
  <svg {...base(p)}>
    <path d="M15.5 5.5l3 3L9 18H6v-3z" />
  </svg>
);
export const Captions = (p: P & { on?: boolean }) => {
  const { on, ...rest } = p;
  return (
    <svg {...base(rest)}>
      <rect x="3" y="5.5" width="18" height="13" rx="3" fill={on ? "currentColor" : "none"} />
      <path
        d="M10.2 10.4a2.2 2.2 0 1 0 0 3.2M16.7 10.4a2.2 2.2 0 1 0 0 3.2"
        stroke={on ? "var(--caption-ink, #000)" : "currentColor"}
      />
    </svg>
  );
};
export const Heart = (p: P & { filled?: boolean }) => {
  const { filled, ...rest } = p;
  return (
    <svg {...base(rest)}>
      <path
        d="M12 20s-7.5-4.6-7.5-10.2A4.3 4.3 0 0 1 12 7.4a4.3 4.3 0 0 1 7.5 2.4C19.5 15.4 12 20 12 20z"
        fill={filled ? "currentColor" : "none"}
      />
    </svg>
  );
};
export const Repeat = (p: P) => (
  <svg {...base(p)}>
    <path d="M17 3l3 3-3 3M4 11V9a3 3 0 0 1 3-3h13M7 21l-3-3 3-3M20 13v2a3 3 0 0 1-3 3H4" />
  </svg>
);
export const Note = (p: P) => (
  <svg {...base(p)}>
    <path d="M5 4h14v11l-5 5H5z M14 20v-5h5M8 9h8M8 13h5" />
  </svg>
);
export const Calendar = (p: P) => (
  <svg {...base(p)}>
    <rect x="3.5" y="5" width="17" height="15" rx="3" />
    <path d="M3.5 10h17M8 3v4M16 3v4" />
  </svg>
);
export const AirplayIcon = (p: P) => (
  <svg {...base(p)}>
    <path d="M6 17H5a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2h-1" />
    <path d="M12 14l5 6H7z" fill="currentColor" stroke="none" />
  </svg>
);
