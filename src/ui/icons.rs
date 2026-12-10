//! Lucide SVG masks sourced from the stable Tauri app's pinned lucide-react package.
//! GPUI applies the active theme color to the white mask.

const LICENSE: &str = include_str!("../../assets/lucide/LICENSE");

macro_rules! lucide_assets {
    ($($name:literal => $file:literal),+ $(,)?) => {
        pub const NAMES: &[&str] = &[$($name),+];

        fn svg(name: &str) -> Option<&'static str> {
            match name {
                $($name => Some(include_str!(concat!("../../assets/lucide/", $file))),)+
                _ => None,
            }
        }
    };
}

lucide_assets! {
    "home" => "house.svg",
    "catalog" => "compass.svg",
    "lists" => "library-big.svg",
    "stats" => "chart-column.svg",
    "moments" => "bookmark-check.svg",
    "clips" => "clapperboard.svg",
    "downloads" => "download.svg",
    "settings" => "settings.svg",
    "filter" => "funnel.svg",
    "sort" => "list-filter.svg",
    "ascending" => "arrow-up-narrow-wide.svg",
    "descending" => "arrow-down-wide-narrow.svg",
    "calendar" => "calendar-days.svg",
    "star" => "star.svg",
    "layers" => "layers.svg",
    "status" => "clock.svg",
    "tags" => "tags.svg",
    "reset" => "rotate-ccw.svg",
    "check" => "check.svg",
    "exclude" => "minus.svg",
    "account" => "log-in.svg",
    "search" => "search.svg",
    "back" => "arrow-left.svg",
    "forward" => "arrow-right.svg",
    "dice" => "dices.svg",
    "keyboard" => "keyboard.svg",
    "spark" => "sparkles.svg",
    "theme" => "palette.svg",
    "minimize" => "minus.svg",
    "maximize" => "square.svg",
    "restore" => "copy-mirrored.svg",
    "close" => "x.svg",
    "layout-grid" => "layout-grid.svg",
    "circle-play" => "circle-play.svg",
    "captions" => "captions.svg",
    "hard-drive" => "hard-drive.svg",
    "scan-text" => "scan-text.svg",
    "languages" => "languages.svg",
    "server" => "server.svg",
    "user-round" => "user-round.svg",
    "log-out" => "log-out.svg",
    "check-circle" => "circle-check.svg",
    "x-circle" => "circle-x.svg",
    "loading" => "loader-circle.svg",
    "play" => "play.svg",
    "play-filled" => "play-filled.svg",
    "pause" => "pause.svg",
    "skip-back" => "skip-back.svg",
    "skip-forward" => "skip-forward.svg",
    "volume" => "volume-2.svg",
    "volume-muted" => "volume-x.svg",
    "enter-fullscreen" => "maximize.svg",
    "exit-fullscreen" => "minimize.svg",
    "thumbs-up" => "thumbs-up.svg",
    "thumbs-down" => "thumbs-down.svg",
    "camera" => "camera.svg",
    "audio" => "audio-lines.svg",
    "theater" => "rectangle-horizontal.svg",
    "star-filled" => "star-filled.svg",
    "history" => "history.svg",
    "zap" => "zap.svg",
    "flame" => "flame.svg",
    "mic" => "mic.svg",
    "subtitles" => "subtitles.svg",
    "cloud-off" => "cloud-off.svg",
    "chevron-left" => "chevron-left.svg",
    "chevron-right" => "chevron-right.svg",
    "info" => "info.svg",
    "external-link" => "external-link.svg",
    "copy" => "copy.svg",
    "link" => "link.svg",
}

pub fn asset(name: &str) -> Option<String> {
    // The license is also included verbatim in the compiled binary and each
    // served mask. A processing instruction is valid outside the root SVG.
    svg(name).map(|image| format!("<?lucide-license\n{LICENSE}\n?>\n{image}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_listed_alias_resolves_to_a_packaged_licensed_svg() {
        assert_eq!(NAMES.len(), NAMES.iter().collect::<HashSet<_>>().len());
        for name in NAMES {
            let image = asset(name).expect("listed alias should load");
            assert!(image.contains(LICENSE), "{name}: missing license");
            assert!(image.contains(r#"viewBox="0 0 24 24""#), "{name}");
            assert!(image.contains(r#"stroke-width="1.75""#), "{name}");
            assert!(image.contains("</svg>"), "{name}");
        }
        assert!(asset("unknown").is_none());
        assert!(asset("../lucide/LICENSE").is_none());
    }

    #[test]
    fn stable_layout_specific_variants_are_preserved() {
        assert!(svg("restore").unwrap().contains(r#"transform="translate(24 0) scale(-1 1)""#));
        assert!(!svg("maximize").unwrap().contains("transform"));
        assert!(svg("star-filled").unwrap().contains(r#"fill="white""#));
        assert!(svg("star").unwrap().contains(r#"fill="none""#));
        assert_eq!(svg("minimize"), svg("exclude"));
        assert_ne!(svg("settings"), svg("layout-grid"));
        assert_ne!(svg("account"), svg("user-round"));
    }
}
