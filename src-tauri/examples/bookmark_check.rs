//! Diagnoses bookmark status changes: prints the title's bookmark, then re-sends its *current*
//! status (no change to the account) in several request shapes and prints raw responses.
use std::sync::Arc;
use anilib_desktop_lib::{api::AnimeApi, auth::TokenStore, net::{ApiClient, ApiConfig}};

/// Entry point: `cargo run --example bookmark_check -- <anime_id>`.
#[tokio::main]
async fn main() {
    let appdata = std::env::var("APPDATA").expect("APPDATA");
    let tokens = Arc::new(TokenStore::load(&std::path::Path::new(&appdata).join("org.anilib.desktop/auth.json")));
    let token = tokens.get().expect("logged in").access_token;
    let api = AnimeApi::new(Arc::new(ApiClient::new(ApiConfig::default(), tokens).expect("client")));
    let id: i64 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(26847);
    let b = api.title_bookmark(id).await.expect("bookmark").expect("title has a bookmark");
    let slug = std::env::args().nth(2).unwrap_or_default();
    println!("bookmark {b:?} slug={slug}");
    let http = reqwest::Client::new();
    let base = "https://api.cdnlibs.org/api";
    let tries: Vec<(&str, String, serde_json::Value)> = vec![
        ("POST", format!("{base}/bookmarks"), serde_json::json!({ "media_type": "anime", "media_slug": slug, "bookmark": { "status": b.status } })),
    ];
    for (m, url, body) in tries {
        let req = if m == "PUT" { http.put(&url) } else { http.post(&url) };
        let res = req
            .bearer_auth(&token)
            .header("Site-Id", "5")
            .header("Accept", "application/json")
            .header("Origin", "https://v4.animelib.org")
            .header("Referer", "https://v4.animelib.org/")
            .json(&body)
            .send()
            .await
            .expect("send");
        let st = res.status();
        let text = res.text().await.unwrap_or_default();
        println!("{m} {url} {body} -> {st} {}", text.chars().take(400).collect::<String>());
    }
}
