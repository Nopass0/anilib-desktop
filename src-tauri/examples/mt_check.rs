//! Manual check of the built-in translator: downloads the models (if missing) into the app data
//! folder and translates a few sample on-screen texts, printing timings.
//!
//! Usage: `cargo run --example mt_check -- [models_dir]`

use std::time::Instant;

use anilib_desktop_lib::mt::{models, BuiltinTranslator};

/// Entry point.
#[tokio::main]
async fn main() {
    let root = std::env::args().nth(1).map(std::path::PathBuf::from).unwrap_or_else(|| {
        let appdata = std::env::var("APPDATA").expect("APPDATA");
        std::path::Path::new(&appdata).join("org.anilib.desktop").join("models")
    });
    println!("models dir: {}", root.display());
    let http = reqwest::Client::new();
    let last = std::cell::Cell::new(-1i64);
    models::download_all(&root, &http, |p| {
        let pct = (p.overall * 100.0) as i64;
        if pct != last.get() {
            last.set(pct);
            println!("download {pct}% {:?} {}", p.id, p.file);
        }
    })
    .await
    .expect("download");
    for m in models::status(&root) {
        println!("{:?}: installed={} bytes={}", m.id, m.installed, m.bytes);
    }

    let t = BuiltinTranslator::spawn(root);
    let samples: [(&str, &str); 6] = [
        ("en", "Next episode"),
        ("en", "To be continued"),
        ("en", "The school festival starts tomorrow."),
        ("ja", "つづく"),
        ("ja", "次回予告"),
        ("ja", "生徒会室"),
    ];
    for (lang, text) in samples {
        let started = Instant::now();
        match t.translate(vec![text.to_owned()], lang).await {
            Ok(out) => println!("[{lang}] {text} -> {} ({} ms)", out.join(" | "), started.elapsed().as_millis()),
            Err(e) => println!("[{lang}] {text} -> ERROR {e}"),
        }
    }
}
