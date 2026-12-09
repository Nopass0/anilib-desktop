//! AniLib desktop – Tauri backend.
//!
//! Modules:
//! * [`net`] – HTTP client with adaptive rate limiting, caching and retries;
//! * [`api`] – typed AniLib API;
//! * [`auth`] – OAuth PKCE login and token storage;
//! * [`media`] – chunked parallel video proxy, prefetch and downloads;
//! * [`ocr`] – realtime Japanese/English text recognition;
//! * [`translate`] – local LLM translation;
//! * [`settings`], [`library`] – persisted user data;
//! * [`commands`] – the IPC surface.

pub mod api;
pub mod auth;
pub mod checkpoints;
pub mod clips;
pub mod commands;
pub mod error;
pub mod events;
pub mod library;
pub mod media;
pub mod mt;
pub mod net;
pub mod ocr;
pub mod openings;
pub mod parallax;
pub mod settings;
pub mod translate;
pub mod crypto;

use std::path::PathBuf;
use std::sync::Arc;

use tauri::Manager;

use crate::commands::AppState;

/// Builds all services and runs the application (blocks until exit).
///
/// # Panics
/// When the Tauri runtime cannot start (missing WebView2 etc.).
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_notification::init())
        .setup(|app| {
            let paths = app.path();
            let data = paths.app_data_dir()?;
            let cache = paths.app_cache_dir()?;
            let videos = paths.video_dir().unwrap_or_else(|_| data.join("downloads"));
            std::fs::create_dir_all(&data)?;

            let settings = settings::SettingsStore::load(&data.join("settings.json"));
            let s = settings.get();
            let tokens = Arc::new(auth::TokenStore::load(&data.join("auth.json")));
            let client = Arc::new(net::ApiClient::new_with_cache_dir(net::ApiConfig::default(), tokens, Some(cache.join("api")))?);
            let downloads_dir = s.downloads_dir.clone().map(PathBuf::from).unwrap_or_else(|| videos.join("AniLib"));
            let media = media::MediaManager::new(
                cache.join("media"),
                downloads_dir,
                &data.join("downloads.json"),
                s.media_tuning(),
                Arc::new(events::TauriSink(app.handle().clone())),
            );
            let models_dir = data.join("models");
            media.set_user_dir(data.join("userimg"));
            media.set_depth_service(parallax::DepthService::spawn(models_dir.clone(), media.depth_dir()));
            // Start the streaming server, the progress ticker and resume unfinished downloads
            // inside the async runtime (they spawn tokio tasks).
            let m = media.clone();
            tauri::async_runtime::block_on(async move {
                media::server::start(m.clone()).await?;
                tokio::spawn(m.clone().run_ticker());
                media::MediaManager::resume_downloads(&m);
                Ok::<(), error::AppError>(())
            })?;

            let api = api::AnimeApi::new(client);
            let api_warm = api.clone();
            tauri::async_runtime::spawn(async move {
                api_warm.warmup().await;
            });

            app.manage(AppState {
                api,
                auth_transition: tokio::sync::Mutex::new(()),
                media,
                ocr: ocr::OcrService::new(),
                translator: translate::Translator::new(),
                settings,
                history: library::History::load(&data.join("history.json")),
                builtin_mt: mt::BuiltinTranslator::spawn(models_dir),
                mt_downloading: std::sync::atomic::AtomicBool::new(false),
                checkpoints: checkpoints::CheckpointStore::load(&data.join("checkpoints.json")),
                clips: clips::ClipStore::load(&data.join("clips.json")),
                openings: openings::OpeningStore::load(data.join("openings.json")),
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::settings_get,
            commands::settings_set,
            commands::open_devtools,
            commands::auth_status,
            commands::auth_login,
            commands::auth_import,
            commands::auth_logout,
            commands::api_catalog,
            commands::api_latest,
            commands::api_title,
            commands::api_relations,
            commands::api_similar,
            commands::api_episodes,
            commands::api_episode,
            commands::api_constants,
            commands::api_folders,
            commands::api_bookmarks,
            commands::api_set_bookmark,
            commands::api_remove_bookmark,
            commands::media_resolve,
            commands::image_base,
            commands::depth_base,
            commands::parallax_base,
            commands::media_open,
            commands::media_progress,
            commands::media_prefetch,
            commands::media_stop_prefetch,
            commands::downloads_list,
            commands::download_start,
            commands::download_cancel,
            commands::download_remove,
            commands::download_remove_title,
            commands::pip_open,
            commands::dim_screens,
            commands::downloads_dir,
            commands::cache_usage,
            commands::cache_clear,
            commands::ocr_status,
            commands::ocr_frame,
            commands::ocr_reset,
            commands::translate_texts,
            commands::translator_status,
            commands::mt_status,
            commands::mt_download,
            commands::depth_download,
            commands::depth_mini_download,
            commands::moge_download,
            commands::triposr_download,
            commands::upscale_download,
            commands::decide_download,
            commands::api_comments,
            commands::checkpoint_add,
            commands::checkpoint_list,
            commands::checkpoint_remove,
            commands::thumb_save,
            commands::thumbs_existing,
            commands::thumb_base,
            commands::subtitle_fetch,
            commands::debug_log,
            commands::opening_get,
            commands::opening_set,
            commands::opening_remove,
            commands::clip_save,
            commands::clips_list,
            commands::clip_remove,
            commands::clip_url,
            commands::clips_dir,
            commands::user_image_save,
            commands::user_image_base,
            commands::history_save,
            commands::history_recent,
            commands::history_all,
            commands::history_title,
            commands::history_forget,
            commands::screenshot_save,
        ])
        .run(tauri::generate_context!())
        .expect("error while running the AniLib desktop application");
}
