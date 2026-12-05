import { useCallback, useEffect, useState } from "react";
import { Hud } from "./components/Hud";
import { Library } from "./components/Library";
import { PlayerView } from "./components/PlayerView";
import { player, usePlayerState, type SpikeInfo } from "./lib/player";

type View = { kind: "library" } | { kind: "player"; title: string };

export default function App() {
  const state = usePlayerState();
  const [view, setView] = useState<View>({ kind: "library" });
  const [info, setInfo] = useState<SpikeInfo | null>(null);
  const [showHud, setShowHud] = useState(true);
  const [blurStress, setBlurStress] = useState(false);
  const [toast, setToast] = useState<string | null>(null);

  // The player starts after the webview exists; poll briefly until it's ready.
  useEffect(() => {
    let alive = true;
    const poll = async () => {
      try {
        const i = await player.info();
        if (!alive) return;
        setInfo(i);
        if (!i.ready) setTimeout(poll, 300);
      } catch {
        if (alive) setTimeout(poll, 500);
      }
    };
    poll();
    return () => {
      alive = false;
    };
  }, []);

  const play = useCallback(async (source: string, title: string) => {
    try {
      await player.load(source);
      setView({ kind: "player", title });
    } catch (e) {
      setToast(String(e));
      setTimeout(() => setToast(null), 4000);
    }
  }, []);

  const exit = useCallback(() => {
    player.stop().catch(() => {});
    setView({ kind: "library" });
  }, []);

  // In the player, the page background goes transparent so the video shows through.
  // In window mode the video is elsewhere, so keep the page opaque.
  const transparent = view.kind === "player" && info?.mode !== "window";
  useEffect(() => {
    document.documentElement.classList.toggle("see-through", transparent);
  }, [transparent]);

  useEffect(() => {
    if (view.kind !== "player") return;
    const onKey = (e: KeyboardEvent) => {
      if (e.target instanceof HTMLInputElement && e.target.type !== "range") return;
      const actions: Record<string, () => void> = {
        " ": () => player.togglePause(),
        k: () => player.togglePause(),
        ArrowLeft: () => player.seekBy(-10),
        ArrowRight: () => player.seekBy(10),
        ArrowUp: () => player.set("volume", Math.min(100, (state.volume ?? 100) + 5)),
        ArrowDown: () => player.set("volume", Math.max(0, (state.volume ?? 100) - 5)),
        m: () => player.set("mute", !state.muted),
        h: () => setShowHud((v) => !v),
        b: () => setBlurStress((v) => !v),
        ".": () => player.command("frame-step"),
        Escape: exit,
      };
      const act = actions[e.key];
      if (act) {
        e.preventDefault();
        act();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [view.kind, state.volume, state.muted, exit]);

  return (
    <>
      <div className="drag-strip" data-tauri-drag-region />
      {view.kind === "library" ? (
        <Library info={info} onPlay={play} />
      ) : (
        <>
          <PlayerView
            title={view.title}
            state={state}
            showHud={showHud}
            blurStress={blurStress}
            onToggleHud={() => setShowHud((v) => !v)}
            onExit={exit}
          />
          {showHud && <Hud state={state} info={info} blurStress={blurStress} />}
          {info?.mode === "window" && (
            <p className="window-note">Video is playing in a separate mpv window ({info.platform}).</p>
          )}
        </>
      )}
      {toast && <div className="toast">{toast}</div>}
    </>
  );
}
