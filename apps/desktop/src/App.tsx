import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useRef, useState } from "react";
import { DiarySheet, type DiaryTarget } from "./components/DiarySheet";
import { Hud } from "./components/Hud";
import { RateToast } from "./components/RateToast";
import { Nav, type Tab } from "./components/Nav";
import { PlayerView } from "./components/PlayerView";
import { SourcePicker } from "./components/SourcePicker";
import { SkipButton } from "./components/SkipButton";
import { UpNextCard } from "./components/UpNextCard";
import type { AddonSubtitle, DiaryEntry, PlayContext, Progress } from "./lib/api";
import { handleArrowNav } from "./lib/focus";
import { useSkip } from "./lib/skip";
import { useSubtitles } from "./lib/subtitles";
import { useTorrentStats } from "./lib/torrent";
import { airplay, airplayable, useAirplayState, type Prep } from "./lib/airplay";
import { AirplayScreen } from "./components/AirplayScreen";
import { useUpNext, type NowPlaying } from "./lib/upNext";
import { formatTime, player, usePlayerState, type MetaPreview, type SpikeInfo } from "./lib/player";
import { Addons } from "./screens/Addons";
import { Detail } from "./screens/Detail";
import { Home } from "./screens/Home";
import { Lab } from "./screens/Lab";
import { Library, type LibraryView } from "./screens/Library";
import { PlaylistScreen } from "./screens/PlaylistScreen";
import { Search } from "./screens/Search";

type Screen =
  | { name: Tab }
  | { name: "detail"; kind: string; id: string; preview?: MetaPreview }
  | { name: "playlist"; id: number };

interface Picking {
  kind: string;
  context: PlayContext;
  heading: string;
}

export default function App() {
  const state = usePlayerState();
  const [stack, setStack] = useState<Screen[]>([{ name: "home" }]);
  const [picking, setPicking] = useState<Picking | null>(null);
  const [playing, setPlaying] = useState<string | null>(null);
  const [nowPlaying, setNowPlaying] = useState<NowPlaying | null>(null);
  const [info, setInfo] = useState<SpikeInfo | null>(null);
  const [showHud, setShowHud] = useState(false);
  const [tracksOpen, setTracksOpen] = useState(false);
  const [libraryView, setLibraryView] = useState<LibraryView>("saved");
  const [diaryTarget, setDiaryTarget] = useState<DiaryTarget | null>(null);
  const [diaryVersion, setDiaryVersion] = useState(0);
  const [justLogged, setJustLogged] = useState<DiaryEntry | null>(null);
  const [blurStress, setBlurStress] = useState(false);
  const [toast, setToast] = useState<string | null>(null);
  const [refreshKey, setRefreshKey] = useState(0);

  const screen = stack[stack.length - 1];
  const tab: Tab | null = screen.name === "detail" ? null : screen.name === "playlist" ? "library" : screen.name;

  // Finishing a film or episode logs it; offer a quick rating once the
  // player is closed (or straight away if nothing is playing).
  useEffect(() => {
    const off = listen<DiaryEntry>("diary://logged", (e) => {
      setJustLogged(e.payload);
      setDiaryVersion((v) => v + 1);
    });
    return () => {
      off.then((f) => f()).catch(() => {});
    };
  }, []);

  const say = useCallback((text: string) => {
    setToast(text);
    setTimeout(() => setToast(null), 4000);
  }, []);

  // The player and core start after the webview exists; poll until ready.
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

  const push = (s: Screen) => setStack((st) => [...st, s]);
  const back = () => setStack((st) => (st.length > 1 ? st.slice(0, -1) : st));
  const goTab = (t: Tab) => setStack([{ name: t }]);
  const open = (kind: string, id: string, preview?: MetaPreview) => push({ name: "detail", kind, id, preview });

  const resume = (p: Progress) => {
    push({ name: "detail", kind: p.kind, id: p.metaId });
    setPicking({
      kind: p.kind,
      heading: p.name,
      context: {
        videoId: p.videoId,
        metaId: p.metaId,
        kind: p.kind,
        name: p.name,
        poster: p.poster,
        background: p.background,
        season: p.season,
        episode: p.episode,
      },
    });
  };

  const startedPlaying = (
    title: string,
    resumedAt: number | null,
    source: { bingeGroup: string | null; addonUrl: string; streamSubtitles: AddonSubtitle[]; torrent: boolean; shareable: boolean; shareBlock: string | null },
  ) => {
    if (picking) {
      setNowPlaying({ kind: picking.kind, context: picking.context, heading: title, ...source });
    }
    setPicking(null);
    setPlaying(title);
    if (resumedAt) say(`Resuming from ${formatTime(resumedAt)}`);
  };

  const playLab = useCallback(
    async (source: string, title: string) => {
      try {
        await player.load(source);
        setNowPlaying(null);
        setShowHud(true);
        setPlaying(title);
      } catch (e) {
        say(String(e));
      }
    },
    [say],
  );

  const exitPlayer = useCallback(() => {
    player.stop().catch(() => {});
    setTracksOpen(false);
    setPlaying(null);
    setNowPlaying(null);
    setRefreshKey((k) => k + 1);
  }, []);

  const skipCtl = useSkip({
    fileKey: playing === null ? null : (nowPlaying?.context.videoId ?? `lab:${playing}`),
    nowPlaying,
    state,
  });

  const subs = useSubtitles({
    nowPlaying,
    state,
    fileKey: playing === null ? null : (nowPlaying?.context.videoId ?? `lab:${playing}`),
  });

  const torrentStats = useTorrentStats(playing !== null && !!nowPlaying?.torrent);
  const airplayState = useAirplayState();
  const canAirplay = airplayable(state, !!nowPlaying?.shareable, nowPlaying?.shareBlock);

  // Repackaging for AirPlay belongs to one video; a new one starts over.
  const [airplayPrep, setAirplayPrep] = useState<Prep>("idle");
  const prepFor = useRef<NowPlaying | null>(null);
  useEffect(() => {
    prepFor.current = nowPlaying;
    setAirplayPrep("idle");
  }, [nowPlaying]);
  useEffect(() => {
    const off = listen("airplay://unprepared", () => setAirplayPrep("idle"));
    return () => {
      off.then((f) => f()).catch(() => {});
    };
  }, []);
  const prepareAirplay = useCallback(async () => {
    const forVideo = prepFor.current;
    setAirplayPrep("preparing");
    try {
      const note = await airplay.prepare();
      if (prepFor.current === forVideo) setAirplayPrep("ready");
      if (note) say(note);
    } catch (e) {
      if (prepFor.current === forVideo) setAirplayPrep("idle");
      say(String(e));
    }
  }, [say]);

  const subsKey = `${subs.activeTrack?.id ?? "off"}|${(state.subDelay ?? 0).toFixed(1)}`;
  // A stream prepared with other subtitles is stale: prepare again.
  const preparedWith = useRef<string | null>(null);
  useEffect(() => {
    if (airplayPrep !== "ready") preparedWith.current = null;
    else if (preparedWith.current === null) preparedWith.current = subsKey;
    else if (preparedWith.current !== subsKey && !airplayState.active) setAirplayPrep("idle");
  }, [airplayPrep, subsKey, airplayState.active]);

  // Subtitles turned on, off, changed or nudged while the TV plays: remake
  // its stream from where it is, once the person stops changing them.
  const tvAt = useRef(0);
  tvAt.current = airplayState.position ?? 0;
  const lastSubsKey = useRef<string | null>(null);
  useEffect(() => {
    if (!airplayState.active) {
      lastSubsKey.current = null;
      return;
    }
    if (lastSubsKey.current === null) {
      lastSubsKey.current = subsKey;
      return;
    }
    if (lastSubsKey.current === subsKey) return;
    const t = window.setTimeout(() => {
      lastSubsKey.current = subsKey;
      say("Updating subtitles on your TV…");
      airplay
        .resubtitle(tvAt.current)
        .then((note) => note && say(note))
        .catch((e) => say(String(e)));
    }, 1200);
    return () => window.clearTimeout(t);
  }, [airplayState.active, subsKey, say]);

  const upNext = useUpNext({
    nowPlaying,
    state,
    creditsStart: skipCtl.creditsStart,
    onAdvance: useCallback(
      (np: NowPlaying) => {
        setNowPlaying(np);
        setPlaying(np.heading);
        setRefreshKey((k) => k + 1);
      },
      [],
    ),
    onChooseSource: useCallback(
      (kind: string, context: PlayContext, heading: string) => {
        exitPlayer();
        setPicking({ kind, context, heading });
      },
      [exitPlayer],
    ),
    onStop: exitPlayer,
    onError: say,
  });

  // See-through page while video plays under the webview.
  const transparent = playing !== null && info?.mode !== "window";
  useEffect(() => {
    document.documentElement.classList.toggle("see-through", transparent);
  }, [transparent]);

  // Keyboard: player shortcuts while playing, arrow navigation elsewhere.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (playing === null) {
        if (picking) return;
        if (e.key === "Escape" || (e.key === "Backspace" && !(e.target instanceof HTMLInputElement))) {
          if (stack.length > 1) {
            e.preventDefault();
            back();
          }
          return;
        }
        handleArrowNav(e);
        return;
      }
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
        s: () => skipCtl.skip(),
        c: () => {
          subs.toggle().then(say);
        },
        z: () => say(subs.nudgeDelay(-0.1)),
        x: () => say(subs.nudgeDelay(0.1)),
        Escape: () => (tracksOpen ? setTracksOpen(false) : exitPlayer()),
      };
      // While the TV plays, the keys drive it instead of mpv.
      if (airplayState.active) {
        const tv: Record<string, () => void> = {
          " ": () => (airplayState.paused ? airplay.play() : airplay.pause()),
          k: () => (airplayState.paused ? airplay.play() : airplay.pause()),
          ArrowLeft: () => airplay.seek(Math.max(0, (airplayState.position ?? 0) - 10)),
          ArrowRight: () => airplay.seek((airplayState.position ?? 0) + 10),
        };
        if (tv[e.key]) {
          e.preventDefault();
          tv[e.key]();
          return;
        }
      }
      const act = actions[e.key];
      if (act) {
        e.preventDefault();
        act();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [playing, picking, stack.length, state.volume, state.muted, exitPlayer, skipCtl, subs, say, tracksOpen, airplayState]);

  if (playing !== null) {
    return (
      <>
        <div className="drag-strip" data-tauri-drag-region />
        <PlayerView
          title={playing}
          state={state}
          showHud={showHud}
          blurStress={blurStress}
          subs={subs}
          torrent={torrentStats}
          canAirplay={canAirplay}
          airplayActive={airplayState.active}
          airplayPrep={airplayPrep}
          onAirplayPrepare={prepareAirplay}
          tracksOpen={tracksOpen}
          onTracks={setTracksOpen}
          onToggleHud={() => setShowHud((v) => !v)}
          onExit={exitPlayer}
        />
        {showHud && <Hud state={state} info={info} blurStress={blurStress} torrent={torrentStats} />}
        {airplayState.active && (
          <AirplayScreen
            state={airplayState}
            title={playing}
            background={nowPlaying?.context.background}
            subtitlesOn={!!subs.activeTrack}
            onSubtitles={() => {
              subs.toggle().then(say);
            }}
          />
        )}
        {skipCtl.active && !upNext.next && (
          <SkipButton
            segment={skipCtl.active}
            countdown={skipCtl.countdown}
            prefs={skipCtl.prefs}
            onSkip={skipCtl.skip}
            onWatch={skipCtl.watch}
            onToggleAlways={skipCtl.toggleAlways}
          />
        )}
        {upNext.next && (
          <UpNextCard
            next={upNext.next}
            countdown={upNext.countdown}
            countdownTotal={upNext.countdownTotal}
            askStillWatching={upNext.askStillWatching}
            onPlay={upNext.play}
            onChooseSource={upNext.chooseSource}
            onDismiss={upNext.dismiss}
          />
        )}
        {info?.mode === "window" && <p className="window-note">Video is playing in a separate mpv window ({info.platform}).</p>}
        {toast && <div className="toast info">{toast}</div>}
      </>
    );
  }

  return (
    <>
      <div className="drag-strip" data-tauri-drag-region />
      <Nav tab={tab} canGoBack={stack.length > 1} onTab={goTab} onBack={back} />
      {info && !info.ready ? (
        <main className="page center-fill">
          <span className="spinner" />
        </main>
      ) : (
        <>
          {screen.name === "home" && <Home key={refreshKey} onOpen={open} onResume={resume} onAddons={() => goTab("addons")} />}
          {screen.name === "search" && <Search onOpen={open} />}
          {screen.name === "library" && (
            <Library
              key={refreshKey}
              view={libraryView}
              onView={setLibraryView}
              diaryVersion={diaryVersion}
              onEditDiary={(entry) => setDiaryTarget({ mode: "edit", entry })}
              onOpen={open}
              onOpenPlaylist={(id) => push({ name: "playlist", id })}
            />
          )}
          {screen.name === "playlist" && (
            <PlaylistScreen
              key={`${screen.id}:${refreshKey}`}
              id={screen.id}
              onOpen={open}
              onDeleted={() => {
                back();
                setRefreshKey((k) => k + 1);
              }}
            />
          )}
          {screen.name === "addons" && <Addons onChanged={() => setRefreshKey((k) => k + 1)} />}
          {screen.name === "lab" && <Lab info={info} onPlay={playLab} />}
          {screen.name === "detail" && (
            <Detail
              key={`${screen.kind}:${screen.id}`}
              kind={screen.kind}
              id={screen.id}
              preview={screen.preview}
              refreshKey={refreshKey}
              diaryVersion={diaryVersion}
              onLog={(input) => setDiaryTarget({ mode: "new", input })}
              onEditDiary={(entry) => setDiaryTarget({ mode: "edit", entry })}
              onShowDiary={() => {
                setLibraryView("diary");
                goTab("library");
              }}
              onChooseSource={(context, heading) => setPicking({ kind: screen.kind, context, heading })}
            />
          )}
        </>
      )}
      {picking && (
        <SourcePicker
          kind={picking.kind}
          context={picking.context}
          heading={picking.heading}
          onPlaying={startedPlaying}
          onClose={() => setPicking(null)}
        />
      )}
      {justLogged && !diaryTarget && (
        <RateToast
          entry={justLogged}
          onChange={(e) => {
            setJustLogged(e);
            setDiaryVersion((v) => v + 1);
          }}
          onMore={(entry) => {
            setJustLogged(null);
            setDiaryTarget({ mode: "edit", entry });
          }}
          onClose={() => setJustLogged(null)}
        />
      )}
      {diaryTarget && (
        <DiarySheet
          target={diaryTarget}
          onClose={() => setDiaryTarget(null)}
          onSaved={() => {
            setDiaryTarget(null);
            setDiaryVersion((v) => v + 1);
          }}
          onDeleted={() => {
            setDiaryTarget(null);
            setDiaryVersion((v) => v + 1);
          }}
        />
      )}
      {toast && <div className="toast">{toast}</div>}
    </>
  );
}
