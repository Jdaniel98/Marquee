import { Beaker, Bookmark, Chevron, Home, Puzzle, Search } from "./icons";

export type Tab = "home" | "search" | "library" | "addons" | "lab";

const TABS: { id: Tab; label: string; Icon: typeof Home }[] = [
  { id: "home", label: "Home", Icon: Home },
  { id: "search", label: "Search", Icon: Search },
  { id: "library", label: "Library", Icon: Bookmark },
  { id: "addons", label: "Addons", Icon: Puzzle },
  { id: "lab", label: "Lab", Icon: Beaker },
];

export function Nav({ tab, canGoBack, onTab, onBack }: { tab: Tab | null; canGoBack: boolean; onTab: (t: Tab) => void; onBack: () => void }) {
  return (
    <nav className="nav" data-tauri-drag-region>
      {canGoBack && (
        <button className="icon-btn nav-back" onClick={onBack} aria-label="Back">
          <Chevron />
        </button>
      )}
      <div className="nav-tabs glass" role="tablist">
        {TABS.map(({ id, label, Icon }) => (
          <button key={id} role="tab" aria-selected={tab === id} className={`nav-tab ${tab === id ? "on" : ""}`} onClick={() => onTab(id)}>
            <Icon width={16} height={16} />
            {label}
          </button>
        ))}
      </div>
    </nav>
  );
}
