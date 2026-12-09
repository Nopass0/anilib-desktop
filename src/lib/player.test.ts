import { describe, expect, it } from "vitest";
import { episode, player } from "../test/fixtures";
import { isDirect, keyToAction, maxQuality, nextEpisodes, pickQuality, prevEpisode, rankPlayers, sortEpisodes, stepSpeed } from "./player";

describe("players", () => {
  const kodik = player({ id: 1, player: "Kodik", video: null, src: "//kodik/x", views: 99999, team: { id: 1, name: "Kodik team", cover: null } });
  const direct = player({ id: 2, views: 5 });
  const preferred = player({ id: 3, views: 1, team: { id: 9, name: "Любимые", cover: null } });

  it("detects direct sources", () => {
    expect(isDirect(direct)).toBe(true);
    expect(isDirect(kodik)).toBe(false);
    expect(isDirect(player({ video: { id: 1, quality: [] } }))).toBe(false);
  });

  it("ranks direct first, then preferred team", () => {
    const ranked = rankPlayers([kodik, direct, preferred], { team: "Любимые", translationType: null });
    expect(ranked.map((p) => p.id)).toEqual([3, 2, 1]);
  });

  it("picks the closest quality not above the preference", () => {
    const qs = direct.video!.quality;
    expect(pickQuality(qs, 1080)?.quality).toBe(1080);
    expect(pickQuality(qs, 900)?.quality).toBe(720);
    expect(pickQuality(qs, 360)?.quality).toBe(720);
    expect(pickQuality([], 720)).toBeNull();
    expect(maxQuality(qs)?.quality).toBe(1080);
  });
});

describe("episodes", () => {
  const eps = [episode({ id: 3, number: "3", item_number: 3 }), episode({ id: 1, number: "1", item_number: 1 }), episode({ id: 2, number: "2", item_number: 2 })];
  it("sorts and navigates", () => {
    expect(sortEpisodes(eps).map((e) => e.id)).toEqual([1, 2, 3]);
    expect(nextEpisodes(eps, 1, 2).map((e) => e.id)).toEqual([2, 3]);
    expect(nextEpisodes(eps, 3, 2)).toEqual([]);
    expect(nextEpisodes(eps, 999, 2)).toEqual([]);
    expect(prevEpisode(eps, 2)?.id).toBe(1);
    expect(prevEpisode(eps, 1)).toBeNull();
  });
  it("falls back to season/number ordering", () => {
    const s = sortEpisodes([episode({ id: 1, season: "2", number: "1", item_number: null }), episode({ id: 2, season: "1", number: "12", item_number: null })]);
    expect(s.map((e) => e.id)).toEqual([2, 1]);
  });
});

describe("keyboard", () => {
  it("maps keys incl. Russian layout and ignores inputs/modifiers", () => {
    expect(keyToAction({ key: " " })).toBe("togglePlay");
    expect(keyToAction({ key: "L" })).toBe("fwd10");
    expect(keyToAction({ key: "д" })).toBe("fwd10");
    expect(keyToAction({ key: "ArrowLeft" })).toBe("back5");
    expect(keyToAction({ key: "N", shiftKey: true })).toBe("next");
    expect(keyToAction({ key: "t" })).toBe("ocr");
    expect(keyToAction({ key: "f", ctrlKey: true })).toBeNull();
    expect(keyToAction({ key: "f", targetIsInput: true })).toBeNull();
    expect(keyToAction({ key: "F12" })).toBeNull();
  });
  it("steps speed within bounds", () => {
    expect(stepSpeed(1, 1)).toBe(1.15);
    expect(stepSpeed(1, -1)).toBe(0.75);
    expect(stepSpeed(2, 1)).toBe(2);
    expect(stepSpeed(0.5, -1)).toBe(0.5);
  });
});
