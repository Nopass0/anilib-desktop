//! Prints subtitle files of every player of an episode, exactly as the app sees them.
use std::sync::Arc;
use anilib_desktop_lib::{api::AnimeApi, auth::TokenStore, net::{ApiClient, ApiConfig}};

/// Entry point: `cargo run --example api_check -- <anime_id>`.
#[tokio::main]
async fn main() {
    let appdata = std::env::var("APPDATA").expect("APPDATA");
    let tokens = Arc::new(TokenStore::load(&std::path::Path::new(&appdata).join("org.anilib.desktop/auth.json")));
    let api = AnimeApi::new(Arc::new(ApiClient::new(ApiConfig::default(), tokens).expect("client")));
    let id: i64 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(26685);
    let eps = api.episodes(id).await.expect("episodes");
    let ep = api.episode(eps[0].id).await.expect("episode");
    for p in ep.players.unwrap_or_default() {
        if p.player == "Animelib" {
            println!("{} {:?} subs={:?}", p.id, p.team.map(|t| t.name), p.subtitles.iter().map(|s| (&s.format, &s.src)).collect::<Vec<_>>());
        }
    }
    let json = serde_json::to_string(&api.episode(eps[0].id).await.expect("ep")).expect("json");
    println!("serialized has 'subtitles':[{{ -> {}", json.contains("\"subtitles\":[{"));
}
