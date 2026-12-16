use serde_json::json;
use tempfile::tempdir;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    task::JoinHandle,
};

use super::*;

const EPISODE_ID: &str = "100-001";

fn catalog(original_episodes: &str) -> String {
    json!([{
        "title": "Test Arc",
        "episodes": [{
            "id": EPISODE_ID,
            "episode": 1,
            "title": "Episode One",
            "episodes": original_episodes,
        }],
    }])
    .to_string()
}

async fn serve(replies: Vec<(&'static str, String)>) -> (String, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/arcs.json", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        for (status, body) in replies {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            let mut buffer = [0; 512];
            while !request.ends_with(b"\r\n\r\n") {
                let read = stream.read(&mut buffer).await.unwrap();
                assert_ne!(read, 0, "request ended before its headers");
                request.extend_from_slice(&buffer[..read]);
            }
            assert!(request.starts_with(b"GET /arcs.json "));
            let response = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(response.as_bytes()).await.unwrap();
        }
    });
    (url, server)
}

fn range(start: i64, end: i64) -> EpisodeRange {
    EpisodeRange { start, end }
}

#[tokio::test]
async fn fetch_caches_disjoint_ranges_and_refresh_retries_temporary_errors() {
    let directory = tempdir().unwrap();
    let repository = Repository::in_memory().await.unwrap();
    let (url, server) = serve(vec![
        ("200 OK", catalog("Ep. 1—3, 19 (Intro), Episode of Sabo")),
        ("503 Service Unavailable", String::new()),
        ("200 OK", catalog("Ep. 4-5, 19")),
    ])
    .await;
    let registry = EpisodeRegistry::with_source(
        repository.clone(),
        url,
        directory.path().join("episodes_override.json"),
    )
    .unwrap();

    assert_eq!(
        registry.get(EPISODE_ID).await.unwrap(),
        Some(vec![range(1, 3), range(19, 19)])
    );
    let episode = repository.get_episode(EPISODE_ID).await.unwrap().unwrap();
    assert_eq!(episode.original_episode_numbers, vec![1, 2, 3, 19]);
    assert_eq!(episode.arc, "Test Arc");
    assert_eq!(
        registry.refresh(EPISODE_ID).await.unwrap(),
        Some(vec![range(4, 5), range(19, 19)])
    );
    assert!(
        repository
            .episodes_for_original(2)
            .await
            .unwrap()
            .is_empty()
    );
    server.await.unwrap();
}

#[tokio::test]
async fn falls_back_to_persisted_cache_on_404_and_when_offline() {
    let directory = tempdir().unwrap();
    let database_path = directory.path().join("cache.db");
    let override_path = directory.path().join("episodes_override.json");
    let (url, server) = serve(vec![
        ("200 OK", catalog("Ep. 4-6")),
        ("404 Not Found", String::new()),
    ])
    .await;
    let registry = EpisodeRegistry::with_source(
        Repository::open(&database_path).await.unwrap(),
        &url,
        &override_path,
    )
    .unwrap();
    let expected = Some(vec![range(4, 6)]);
    assert_eq!(registry.get(EPISODE_ID).await.unwrap(), expected);
    drop(registry);

    let registry = EpisodeRegistry::with_source(
        Repository::open(&database_path).await.unwrap(),
        &url,
        &override_path,
    )
    .unwrap();
    assert_eq!(registry.refresh(EPISODE_ID).await.unwrap(), expected);
    server.await.unwrap();
    assert_eq!(registry.get(EPISODE_ID).await.unwrap(), expected);
    assert_eq!(registry.refresh(EPISODE_ID).await.unwrap(), expected);
}

#[tokio::test]
async fn overrides_take_precedence_without_altering_cached_mappings() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("episodes_override.json");
    let repository = Repository::in_memory().await.unwrap();
    repository
        .upsert_episode(&Episode {
            id: EPISODE_ID.into(),
            arc: "Test Arc".into(),
            episode_number: 1,
            title: "Episode One".into(),
            original_episode_numbers: vec![1, 2, 3],
        })
        .await
        .unwrap();
    let registry = EpisodeRegistry::with_source(repository.clone(), "not a URL", &path).unwrap();
    tokio::fs::write(&path, r#"{"100-001": "11-12, 20", "local-only": "42"}"#)
        .await
        .unwrap();
    let expected = Some(vec![range(11, 12), range(20, 20)]);
    assert_eq!(registry.get(EPISODE_ID).await.unwrap(), expected);
    assert_eq!(registry.refresh(EPISODE_ID).await.unwrap(), expected);
    assert_eq!(
        registry.get("local-only").await.unwrap(),
        Some(vec![range(42, 42)])
    );
    assert!(
        repository
            .get_episode("local-only")
            .await
            .unwrap()
            .is_none()
    );

    tokio::fs::write(&path, r#"{"100-001": "8-3"}"#)
        .await
        .unwrap();
    assert!(matches!(
        registry.get(EPISODE_ID).await,
        Err(RegistryError::InvalidRanges { .. })
    ));
    tokio::fs::remove_file(&path).await.unwrap();
    assert_eq!(
        registry.get(EPISODE_ID).await.unwrap(),
        Some(vec![range(1, 3)])
    );
}

#[tokio::test]
async fn times_out_and_retries_when_the_upstream_stops_responding() {
    let directory = tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/arcs.json", listener.local_addr().unwrap());
    let mut registry = EpisodeRegistry::with_source(
        Repository::in_memory().await.unwrap(),
        url,
        directory.path().join("episodes_override.json"),
    )
    .unwrap();
    registry.client = Client::builder()
        .timeout(Duration::from_millis(100))
        .build()
        .unwrap();
    let server = tokio::spawn(async move {
        let mut connections = Vec::new();
        for _ in 0..ATTEMPTS {
            connections.push(listener.accept().await.unwrap().0);
        }
        connections
    });
    assert!(matches!(
        registry.get(EPISODE_ID).await,
        Err(RegistryError::Http(error)) if error.is_timeout()
    ));
    let connections = tokio::time::timeout(Duration::from_secs(1), server)
        .await
        .expect("the server should receive all retry attempts")
        .unwrap();
    assert_eq!(connections.len(), ATTEMPTS as usize);
}

#[tokio::test]
async fn sync_catalog_populates_all_arcs_and_falls_back_to_overrides_when_offline() {
    let directory = tempdir().unwrap();
    let override_path = directory.path().join("episodes_override.json");
    let repository = Repository::in_memory().await.unwrap();
    let body = json!([
        {
            "arc": 2,
            "title": "Orange Town",
            "episodes": [
                { "id": "ot-00", "episode": 0, "title": "Orange Town Prologue", "episodes": "6" },
                { "id": "ot-01", "episode": 1, "title": "Orange Town 01", "episodes": "6-8" }
            ]
        },
        {
            "arc": 1,
            "title": "Romance Dawn",
            "episodes": [
                { "id": "rd-01", "episode": 1, "title": "Romance Dawn 01", "episodes": "1-3" },
                { "id": "rd-02", "episode": 2, "title": "Romance Dawn 02", "episodes": "4-5" }
            ]
        }
    ])
    .to_string();
    let (url, server) = serve(vec![("200 OK", body)]).await;
    let registry = EpisodeRegistry::with_source(repository.clone(), url, &override_path).unwrap();

    assert_eq!(registry.sync_catalog().await.unwrap(), 3);
    let episodes = repository.list_episodes_with_progress().await.unwrap();
    assert_eq!(
        episodes
            .iter()
            .map(|episode| (episode.id.as_str(), episode.arc_order))
            .collect::<Vec<_>>(),
        [("rd-01", 1), ("rd-02", 1), ("ot-01", 2)]
    );
    assert!(repository.get_episode("ot-00").await.unwrap().is_none());
    assert_eq!(
        repository.get_episode("rd-01").await.unwrap().unwrap().arc,
        "Romance Dawn"
    );
    assert_eq!(
        repository
            .get_episode("ot-01")
            .await
            .unwrap()
            .unwrap()
            .original_episode_numbers,
        vec![6, 7, 8]
    );
    server.await.unwrap();

    // Offline fallback using episodes_override.json into a fresh database.
    let offline_repo = Repository::in_memory().await.unwrap();
    tokio::fs::write(
        &override_path,
        r#"{"offline-03": "10-12", "other-03": "20"}"#,
    )
    .await
    .unwrap();
    let offline_registry = EpisodeRegistry::with_source(
        offline_repo.clone(),
        "http://127.0.0.1:1/arcs.json",
        &override_path,
    )
    .unwrap();
    assert_eq!(offline_registry.sync_catalog().await.unwrap(), 2);
    let synced = offline_repo
        .get_episode("offline-03")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(synced.episode_number, 3);
    assert_eq!(synced.original_episode_numbers, vec![10, 11, 12]);
    let other = offline_repo.get_episode("other-03").await.unwrap().unwrap();
    assert_eq!(other.episode_number, 4);
    assert_eq!(other.original_episode_numbers, vec![20]);
}
