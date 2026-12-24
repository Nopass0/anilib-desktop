//! Native surface tokens, derived from the original desktop palette registry.

use super::{ambient::MotionKind, theme_presets::THEMES};

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Theme {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub bg: u32,
    pub surface: u32,
    pub text: [u32; 3],
    pub accent: [u32; 3],
    pub ambient: [u32; 3],
    pub waves: [[u32; 2]; 3],
    pub motion: MotionKind,
}

#[derive(Clone, Copy)]
pub(super) struct Palette {
    pub background: u32,
    pub chrome: u32,
    pub panel: u32,
    pub control: u32,
    pub hover: u32,
    pub border: u32,
    pub text: u32,
    pub muted: u32,
    pub dim: u32,
    pub accent: u32,
    pub accent_end: u32,
    pub hero_start: u32,
    pub hero_end: u32,
}

/// Mix two opaque RGB tokens in sRGB in the same order as the desktop's color-mix.
fn mix(a: u32, b: u32, percent: u32) -> u32 {
    [16, 8, 0].into_iter().fold(0, |result, shift| {
        let c0 = (a >> shift) & 255;
        let c1 = (b >> shift) & 255;
        result | (((c0 * (100 - percent) + c1 * percent + 50) / 100) << shift)
    })
}

impl Theme {
    pub fn palette(&self) -> Palette {
        Palette {
            background: self.bg,
            chrome: mix(self.bg, self.surface, 25),
            panel: self.surface,
            control: mix(self.surface, self.text[0], 8),
            hover: mix(self.surface, self.text[0], 14),
            border: mix(self.surface, self.text[0], 8),
            text: self.text[0],
            muted: self.text[1],
            dim: self.text[2],
            accent: self.accent[0],
            accent_end: self.accent[2],
            hero_start: mix(self.surface, self.ambient[0], 12),
            hero_end: mix(self.bg, self.ambient[1], 10),
        }
    }

    pub fn matches(&self, lower_query: &str) -> bool {
        self.id.contains(lower_query)
            || self.name.to_lowercase().contains(lower_query)
            || self.description.to_lowercase().contains(lower_query)
    }
}

pub(super) fn all() -> &'static [Theme] { THEMES }
pub(super) fn default() -> &'static Theme { &THEMES[0] }
pub(super) fn by_id(id: &str) -> Option<&'static Theme> {
    THEMES.iter().find(|theme| theme.id == id)
}


/// Outcome of the global random-theme key chord.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RandomThemeKey { Ignore, Select, Consume }

/// Only the exact Ctrl+Shift+T chord is ours. Held repetitions are consumed
/// without changing theme or writing preferences again.
pub(super) fn random_theme_key(
    key: &str, control: bool, shift: bool, alt: bool, platform: bool, held: bool,
) -> RandomThemeKey {
    if !key.eq_ignore_ascii_case("t") || !control || !shift || alt || platform {
        RandomThemeKey::Ignore
    } else if held {
        RandomThemeKey::Consume
    } else {
        RandomThemeKey::Select
    }
}

// Choose uniformly from the other registered presets, matching randomThemeId in Tauri.
fn other_theme_at(current: &str, index: usize) -> Option<&'static Theme> {
    all().iter().filter(|theme| theme.id != current).nth(index)
}

pub(super) fn random_other(current: &str) -> &'static Theme {
    use rand::Rng as _;
    let count = all().iter().filter(|theme| theme.id != current).count();
    if count == 0 { return default(); }
    other_theme_at(current, rand::thread_rng().gen_range(0..count)).unwrap_or_else(default)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_original_presets_have_unique_stable_ids() {
        assert_eq!(all().len(), 40);
        assert_eq!(default().id, "dark");
        let ids: std::collections::HashSet<_> = all().iter().map(|theme| theme.id).collect();
        assert_eq!(ids.len(), all().len());
        assert_eq!(by_id("midnight").unwrap().accent[0], 0x5ec8ff);
        assert_eq!(by_id("oled").unwrap().bg, 0);
        assert_eq!(by_id("tokyo_rain").unwrap().motion, MotionKind::Rain);
        assert!(by_id("not-a-theme").is_none());
    }

    #[test]
    fn only_exact_random_theme_chord_is_consumed_and_never_repeats() {
        for key in ["t", "T", "k", "tab", "enter", " "] {
            for mask in 0..16 {
                for held in [false, true] {
                    let actual = random_theme_key(key, mask & 1 != 0, mask & 2 != 0,
                        mask & 4 != 0, mask & 8 != 0, held);
                    let expected = if matches!(key, "t" | "T") && mask == 3 {
                        if held { RandomThemeKey::Consume } else { RandomThemeKey::Select }
                    } else { RandomThemeKey::Ignore };
                    assert_eq!(actual, expected, "{key:?}, modifiers={mask}, held={held}");
                }
            }
        }
    }

    #[test]
    fn random_theme_pool_matches_tauri_and_excludes_current() {
        for current in all().iter().map(|t| t.id).chain(["unknown-custom-theme"]) {
            let expected: Vec<_> = all().iter().filter(|t| t.id != current).map(|t| t.id).collect();
            for (index, expected_id) in expected.iter().enumerate() {
                assert_eq!(other_theme_at(current, index).unwrap().id, *expected_id);
            }
            assert!(other_theme_at(current, expected.len()).is_none());
            assert!(expected.contains(&random_other(current).id));
        }
    }

    #[test]
    fn matching_uses_name_description_and_id() {
        let tokyo = by_id("tokyo_rain").unwrap();
        assert!(tokyo.matches(&"ДОЖДЬ".to_lowercase()));
        assert!(tokyo.matches(&"НЕОН".to_lowercase()));
        assert!(tokyo.matches("tokyo_"));
        assert!(!tokyo.matches("графит"));
        assert_eq!(mix(0x000000, 0xffffff, 50), 0x808080);
    }
}
