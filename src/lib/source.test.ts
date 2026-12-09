import { describe, expect, it, vi } from "vitest";
import { episode, player } from "../test/fixtures";
import { resolveDirect } from "./source";

describe("resolveDirect", () => {
  it("resolves the best direct player and quality", async () => {
    const deps = {
      episode: vi.fn(async () => episode({ players: [player({ id: 1, player: "Kodik", video: null }), player({ id: 2 })] })),
      resolve: vi.fn(async (d: string | null, h: string) => `https://cdn/${d}${h}`),
    };
    const r = await resolveDirect(deps, 100, { team: null, translationType: null }, 720);
    expect(r?.player.id).toBe(2);
    expect(r?.quality.quality).toBe(720);
    expect(r?.url).toBe("https://cdn/main/a_720.mp4");
    const max = await resolveDirect(deps, 100, { team: null, translationType: null }, "max");
    expect(max?.quality.quality).toBe(1080);
  });

  it("returns null for iframe-only episodes", async () => {
    const deps = { episode: async () => episode({ players: [player({ player: "Kodik", video: null })] }), resolve: vi.fn() };
    expect(await resolveDirect(deps, 1, { team: null, translationType: null }, 1080)).toBeNull();
    expect(deps.resolve).not.toHaveBeenCalled();
  });
});
