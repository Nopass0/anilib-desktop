//! Translation filtering for the latest-episodes feed; catalog data is not involved.

use anilib_native::api::models::{AnimeSummary, Episode};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum FeedFilter {
    All,
    Voice,
    Subtitles,
}

impl FeedFilter {
    pub(super) const ITEMS: [(&'static str, Self, &'static str, Option<&'static str>); 3] = [
        ("feed-all", Self::All, "Все", None),
        ("feed-voice", Self::Voice, "Озвучка", Some("mic")),
        ("feed-subtitles", Self::Subtitles, "Субтитры", Some("subtitles")),
    ];

    fn includes(self, episode: &Episode) -> bool {
        let want = match self {
            Self::All => return true,
            Self::Voice => 2,
            Self::Subtitles => 1,
        };
        episode.players.iter().flatten()
            .any(|player| player.translation_type.as_ref().is_some_and(|kind| kind.id == want))
    }

    fn entries(item: &AnimeSummary) -> &[Episode] {
        item.metadata.as_ref().and_then(|m| m.latest_items.as_ref())
            .map_or(&[], |latest| latest.items.as_slice())
    }

    pub(super) fn has_episodes(self, item: &AnimeSummary) -> bool {
        Self::entries(item).iter().any(|episode| self.includes(episode) && !episode.number.trim().is_empty())
    }

    pub(super) fn numbers(self, item: &AnimeSummary) -> Vec<&str> {
        let mut result = Vec::new();
        for episode in Self::entries(item).iter().filter(|value| self.includes(value)) {
            let number = episode.number.trim();
            if !number.is_empty() && !result.contains(&number) { result.push(number); }
        }
        result.sort_by(|a, b| match (episode_number(a), episode_number(b)) {
            (Some(a), Some(b)) => a.total_cmp(&b),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            _ => a.cmp(b),
        });
        result
    }
}

fn episode_number(text: &str) -> Option<f32> {
    text.replace(',', ".").parse::<f32>().ok().filter(|value| value.is_finite())
}

#[cfg(test)]
mod tests {
    use super::*;
    use anilib_native::api::models::{LabeledId, LatestItems, Player, SummaryMetadata};

    #[test]
    fn real_translation_types_filter_fractional_episode_numbers() {
        fn item(number: &str, kind: i64) -> Episode {
            Episode { number: number.into(), players: Some(vec![Player {
                translation_type: Some(LabeledId { id: kind, label: String::new() }),
                ..Player::default()
            }]), ..Episode::default() }
        }
        let data = AnimeSummary { metadata: Some(SummaryMetadata {
            latest_items: Some(LatestItems { items: vec![item("10", 1), item("2.5", 2), item("2.5", 2)],
                ..LatestItems::default() }), ..SummaryMetadata::default()
        }), ..AnimeSummary::default() };
        assert_eq!(FeedFilter::All.numbers(&data), ["2.5", "10"]);
        assert_eq!(FeedFilter::Voice.numbers(&data), ["2.5"]);
        assert_eq!(FeedFilter::Subtitles.numbers(&data), ["10"]);
        assert!(!FeedFilter::Voice.has_episodes(&AnimeSummary::default()));
    }
}
