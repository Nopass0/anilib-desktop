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
    fn matching_uses_name_description_and_id() {
        let tokyo = by_id("tokyo_rain").unwrap();
        assert!(tokyo.matches(&"ДОЖДЬ".to_lowercase()));
        assert!(tokyo.matches(&"НЕОН".to_lowercase()));
        assert!(tokyo.matches("tokyo_"));
        assert!(!tokyo.matches("графит"));
        assert_eq!(mix(0x000000, 0xffffff, 50), 0x808080);
    }
}
