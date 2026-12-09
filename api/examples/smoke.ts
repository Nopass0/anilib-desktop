/**
 * Live smoke test: public endpoints always, personal ones when `auth.json` exists.
 * Run: `bun run examples/smoke.ts`
 */
import { existsSync } from "node:fs";
import { AnimeLib, docToText, TitleStatusId, commentText } from "../src/index.ts";

const lib = await AnimeLib.create(existsSync("auth.json") ? { authFile: "auth.json" } : {});
console.log("authorized:", lib.authorized);

const found = await lib.anime.search({ q: "Фрирен" });
console.log("search:", found.items.length, "items; first:", found.items[0]?.rus_name, found.items[0]?.rating.average);

const ongoing = await lib.anime.search({ status: [TitleStatusId.Ongoing], sortBy: "last_episode_at", sortType: "desc", include: ["releaseDate"] });
console.log("ongoing:", ongoing.items.slice(0, 3).map((t) => `${t.rus_name ?? t.name} (${t.releaseDate})`));

const slug = found.items[0]!.slug_url;
const d = await lib.anime.get(slug);
console.log("details:", d.rus_name, "| genres:", d.genres?.map((g) => g.name).join(", "), "| studio:", d.publisher?.map((p) => p.name).join(", "));
console.log("summary:", docToText(d.summary).slice(0, 120));

const eps = await lib.episodes.list(d.id);
console.log("episodes:", eps.length, "| watch:", lib.episodes.watchUrl(slug, eps[0]?.id));
const ep = await lib.episodes.get(eps[0]!.id);
console.log("players:", ep.players?.length, ep.players?.[0]?.player, ep.players?.[0]?.team?.name);

const c = await lib.comments.list({ postId: d.id });
console.log("comments:", c.root.length, "roots;", c.replies.length, "replies; first:", c.root[0] ? commentText(c.root[0]).slice(0, 80) : "-");

const genres = await lib.meta.genres();
console.log("genres:", genres.length);

if (lib.authorized) {
  const me = await lib.users.me();
  console.log("me:", me.username, me.id);
  const folders = await lib.users.folders();
  console.log("folders:", folders.map((f) => `${f.id}:${f.name}(${f.count})`).join(" | "));
}
