use std::time::Duration;

use addon_client::{AddonClient, AddonError, ClientConfig, StreamKind};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn client() -> AddonClient {
    AddonClient::new(ClientConfig {
        allow_private_hosts: true,
        timeout: Duration::from_millis(500),
        max_body_bytes: 64 * 1024,
        ..ClientConfig::default()
    })
    .unwrap()
}

fn fixture(name: &str) -> String {
    std::fs::read_to_string(format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

async fn mount(server: &MockServer, at: &str, body: String) {
    Mock::given(method("GET"))
        .and(path(at))
        .respond_with(ResponseTemplate::new(200).set_body_raw(body, "application/json"))
        .mount(server)
        .await;
}

#[tokio::test]
async fn installs_from_any_url_shape_and_fetches_manifest() {
    let server = MockServer::start().await;
    mount(&server, "/manifest.json", fixture("manifest_streams.json")).await;
    let c = client();

    for input in [
        server.uri(),
        format!("{}/manifest.json", server.uri()),
        format!("{}/", server.uri()),
    ] {
        let addon = c.parse_url(&input).unwrap();
        let m = c.fetch_manifest(&addon).await.unwrap();
        assert_eq!(m.id, "org.marquee.fixture.streams");
    }
}

#[tokio::test]
async fn fetches_catalog_with_extras() {
    let server = MockServer::start().await;
    mount(
        &server,
        "/catalog/movie/top/genre=Sci-Fi&skip=100.json",
        fixture("catalog.json"),
    )
    .await;
    let c = client();
    let addon = c.parse_url(&server.uri()).unwrap();

    let cat = c
        .catalog(&addon, "movie", "top", &[("genre", "Sci-Fi"), ("skip", "100")])
        .await
        .unwrap();
    assert_eq!(cat.metas.len(), 2);
    assert_eq!(cat.metas[0].name, "Tears of Steel");
}

#[tokio::test]
async fn fetches_meta_and_streams_and_classifies() {
    let server = MockServer::start().await;
    mount(&server, "/manifest.json", fixture("manifest_streams.json")).await;
    mount(
        &server,
        "/meta/series/tt0903747.json",
        fixture("meta_series.json"),
    )
    .await;
    mount(
        &server,
        "/stream/series/tt0903747:1:2.json",
        fixture("streams.json"),
    )
    .await;
    let c = client();
    let addon = c.parse_url(&server.uri()).unwrap();
    let manifest = c.fetch_manifest(&addon).await.unwrap();

    let meta = c.meta(&addon, "series", "tt0903747").await.unwrap().meta;
    assert_eq!(meta.videos.len(), 2);

    let streams = c
        .streams_if_supported(&addon, &manifest, "series", "tt0903747:1:2")
        .await
        .unwrap()
        .streams;
    let kinds: Vec<_> = streams.iter().map(|s| s.kind()).collect();
    assert!(matches!(kinds[0], StreamKind::Playable { .. }));
    assert_eq!(
        kinds[1],
        StreamKind::Torrent {
            info_hash: "0123456789abcdef0123456789abcdef01234567".into(),
            file_idx: Some(2)
        }
    );
    assert!(matches!(kinds[2], StreamKind::External { .. }));
    assert_eq!(kinds[3], StreamKind::Unsupported);
    assert_eq!(streams.iter().filter(|s| s.is_playable()).count(), 1);
}

#[tokio::test]
async fn skips_unsupported_without_a_request() {
    let server = MockServer::start().await;
    mount(&server, "/manifest.json", fixture("manifest_streams.json")).await;
    let c = client();
    let addon = c.parse_url(&server.uri()).unwrap();
    let manifest = c.fetch_manifest(&addon).await.unwrap();

    let err = c
        .streams_if_supported(&addon, &manifest, "movie", "kitsu:1")
        .await
        .unwrap_err();
    assert!(matches!(err, AddonError::Unsupported { .. }));
    assert_eq!(
        server.received_requests().await.unwrap().len(),
        1,
        "only the manifest was fetched"
    );
}

#[tokio::test]
async fn reports_http_errors_and_bad_json() {
    let server = MockServer::start().await;
    Mock::given(path("/meta/movie/tt1.json"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;
    mount(&server, "/meta/movie/tt2.json", "{not json".into()).await;
    let c = client();
    let addon = c.parse_url(&server.uri()).unwrap();

    assert!(matches!(
        c.meta(&addon, "movie", "tt1").await,
        Err(AddonError::Status(404))
    ));
    assert!(matches!(
        c.meta(&addon, "movie", "tt2").await,
        Err(AddonError::Parse(_))
    ));
}

#[tokio::test]
async fn enforces_size_limit() {
    let server = MockServer::start().await;
    let huge = format!(r#"{{"metas":[],"pad":"{}"}}"#, "x".repeat(100 * 1024));
    mount(&server, "/catalog/movie/top.json", huge).await;
    let c = client();
    let addon = c.parse_url(&server.uri()).unwrap();

    assert!(matches!(
        c.catalog(&addon, "movie", "top", &[]).await,
        Err(AddonError::TooLarge { .. })
    ));
}

#[tokio::test]
async fn times_out_slow_addons() {
    let server = MockServer::start().await;
    Mock::given(path("/stream/movie/tt1.json"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_delay(Duration::from_secs(2))
                .set_body_string("{}"),
        )
        .mount(&server)
        .await;
    let c = client();
    let addon = c.parse_url(&server.uri()).unwrap();

    assert!(matches!(
        c.streams(&addon, "movie", "tt1").await,
        Err(AddonError::Timeout)
    ));
}

#[tokio::test]
async fn refuses_redirects_to_non_http_schemes() {
    let server = MockServer::start().await;
    Mock::given(path("/meta/movie/tt2.json"))
        .respond_with(ResponseTemplate::new(302).insert_header("location", "file:///etc/passwd"))
        .mount(&server)
        .await;
    let c = client();
    let addon = c.parse_url(&server.uri()).unwrap();
    assert!(c.meta(&addon, "movie", "tt2").await.is_err());
}

#[test]
fn strict_client_refuses_private_install_urls() {
    let c = AddonClient::new(ClientConfig::default()).unwrap();
    for bad in [
        "http://127.0.0.1:7000",
        "http://169.254.169.254/latest",
        "http://nas.local/addon",
    ] {
        assert!(
            matches!(c.parse_url(bad), Err(AddonError::BlockedUrl(_))),
            "{bad}"
        );
    }
}

/// Hits the real Cinemeta. Run with `cargo test -- --ignored`.
#[tokio::test]
#[ignore]
async fn live_cinemeta() {
    let c = AddonClient::new(ClientConfig::default()).unwrap();
    let addon = c.parse_url(addon_client::CINEMETA_URL).unwrap();
    let m = c.fetch_manifest(&addon).await.unwrap();
    assert!(m.supports("meta", "movie", "tt0111161"));
    let top = c.catalog(&addon, "movie", "top", &[]).await.unwrap();
    assert!(!top.metas.is_empty());
    // Cinemeta sends episode fields under two names at once.
    let bb = c.meta(&addon, "series", "tt0903747").await.unwrap().meta;
    assert!(bb.videos.len() > 50);
    assert!(
        bb.videos
            .iter()
            .all(|v| v.season.is_some() && v.episode.is_some())
    );
}
