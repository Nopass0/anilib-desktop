/**
 * Test fixtures: minimal valid API objects.
 * @module test/fixtures
 */
import type { AnimeSummary, Episode, Player } from "../lib/types";

/**
 * Builds a title summary.
 * @param over Field overrides.
 */
export function anime(over: Partial<AnimeSummary> = {}): AnimeSummary {
  return {
    id: 1,
    name: "Sousou no Frieren",
    rus_name: "Провожающая в последний путь Фрирен",
    eng_name: "Frieren",
    slug_url: "1--frieren",
    model: "anime",
    cover: { thumbnail: "t.jpg", default: "d.jpg", md: "m.jpg" },
    ageRestriction: null,
    type: { id: 16, label: "TV" },
    rating: { average: "9.35", averageFormated: "9.4", votes: 100, votesFormated: "100", user: 0 },
    status: { id: 1, label: "Онгоинг" },
    releaseDateString: "29 сентября 2023 г.",
    shiki_rate: null,
    last_item_at: null,
    metadata: null,
    ...over,
  };
}

/**
 * Builds a player.
 * @param over Field overrides.
 */
export function player(over: Partial<Player> = {}): Player {
  return {
    id: 10,
    episode_id: 100,
    player: "Animelib",
    translation_type: { id: 2, label: "Озвучка" },
    team: { id: 5, name: "AniLibria", cover: null },
    video_domain: "main",
    src: null,
    video: { id: 1, quality: [{ href: "/a_1080.mp4", quality: 1080, bitrate: 3000 }, { href: "/a_720.mp4", quality: 720, bitrate: 1400 }] },
    subtitles: [],
    timecode: [],
    views: 10,
    ...over,
  };
}

/**
 * Builds an episode.
 * @param over Field overrides.
 */
export function episode(over: Partial<Episode> = {}): Episode {
  return { id: 100, name: "", number: "1", season: "1", anime_id: 1, created_at: null, item_number: 1, status: null, players: null, ...over };
}
