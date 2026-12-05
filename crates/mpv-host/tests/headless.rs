//! Runs a real libmpv with no video or audio output.

use std::sync::mpsc;
use std::time::{Duration, Instant};

use mpv_host::{Player, PlayerOptions, PlayerState, PropValue, RenderMode};

fn wait_for(
    rx: &mpsc::Receiver<PlayerState>,
    what: &str,
    pred: impl Fn(&PlayerState) -> bool,
) -> PlayerState {
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if let Ok(s) = rx.recv_timeout(Duration::from_millis(200))
            && pred(&s)
        {
            return s;
        }
    }
    panic!("timed out waiting for {what}");
}

#[test]
fn plays_pauses_seeks_and_reports_state() {
    let (tx, rx) = mpsc::channel();
    let opts = PlayerOptions {
        mode: RenderMode::Headless,
        ..Default::default()
    };
    let player = Player::new(opts, move |s| {
        let _ = tx.send(s.clone());
    })
    .expect("libmpv should initialise");

    // UI-facing load refuses lavfi; the host handle can still use it for tests.
    assert!(player.load("lavfi://testsrc").is_err());
    player
        .mpv()
        .command(
            "loadfile",
            &["av://lavfi:testsrc=size=640x360:rate=30:duration=30", "replace"],
        )
        .unwrap();

    let s = wait_for(&rx, "file to load", |s| {
        s.loaded && s.position.is_some_and(|p| p > 0.2)
    });
    assert_eq!(s.width, Some(640));
    assert_eq!(s.height, Some(360));

    player.set_property("pause", PropValue::Flag(true)).unwrap();
    wait_for(&rx, "pause", |s| s.paused);

    player
        .command("seek", &["10".into(), "absolute+exact".into()])
        .unwrap();
    wait_for(&rx, "seek", |s| {
        s.position.is_some_and(|p| (p - 10.0).abs() < 0.5)
    });

    // Loading through the host path applies a start position.
    let exe = std::env::current_exe().unwrap();
    let opts = mpv_host::LoadOptions {
        start: Some(5.0),
        headers: vec![("Referer".into(), "https://a.test/".into())],
    };
    // A non-media file fails to play, but the options must be accepted.
    player.load_with(exe.to_str().unwrap(), &opts).unwrap();
    assert_eq!(player.get_string("start").as_deref(), Some("5"));
    assert_eq!(
        player.get_string("http-header-fields").as_deref(),
        Some("Referer: https://a.test/")
    );

    // A file without chapters reports none (and doesn't fail).
    assert!(player.chapters().is_empty());

    // The profile the adaptive renderer switches to must exist in this mpv.
    player.mpv().command("apply-profile", &["fast"]).unwrap();
    assert_eq!(player.state().quality, "default");

    assert!(player.command("run", &["sh".into()]).is_err());
    assert!(
        player
            .set_property("input-ipc-server", PropValue::Str("/tmp/x".into()))
            .is_err()
    );
}
