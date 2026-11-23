/**
 * Top-50 of the last two seasons (summer+autumn 2026) ranked by taste match and site rating.
 * dropped), then lists the newest released titles that the user has not added yet, ranked by match.
 *
 * Run: `bun run examples/personal-report.ts [--since=2026-07-01] [--out=out/report.md] [--max=150]`
 */
import { mkdir, writeFile } from "node:fs/promises";
import { dirname } from "node:path";
import { AnimeLib, TitleStatusId, type AnimeDetails, type AnimeSummary, type Bookmark } from "../src/index.ts";

const arg = (name: string, def: string): string =>
  process.argv.find((a) => a.startsWith(`--${name}=`))?.slice(name.length + 3) ?? def;
const since = arg("since", "2026-07-01");
const outPath = arg("out", "out/top50.md");
const maxDetails = Number(arg("max", "239"));
const today = new Date().toISOString().slice(0, 10);

const lib = await AnimeLib.create({ authFile: "auth.json" });
const me = await lib.users.me();
const folders = await lib.users.folders();
const byName = (n: string): number | undefined => folders.find((f) => f.name === n)?.id;
const F = {
  watching: byName("Смотрю"), planned: byName("Запланировано"), dropped: byName("Брошено"),
  watched: byName("Просмотрено"), favorite: byName("Любимые"), rewatch: byName("Пересматриваю"), onHold: byName("Отложено"),
};
console.error(`user ${me.username}; folders:`, folders.map((f) => `${f.name}=${f.count}`).join(", "));

// 1. Collect the user's lists with weights.
const weights: Array<[number | undefined, number]> = [
  [F.favorite, 3], [F.watched, 1.5], [F.rewatch, 2], [F.watching, 1], [F.onHold, 0.3], [F.dropped, -1.5],
];
const listed = new Map<number, { bm: Bookmark; w: number }>();
for (const [id, w] of weights) {
  if (id === undefined) continue;
  for (const bm of await lib.users.allBookmarks({ status: id })) {
    const prev = listed.get(bm.media_id);
    if (!prev || Math.abs(w) > Math.abs(prev.w)) listed.set(bm.media_id, { bm, w });
  }
}
const plannedIds = new Set<number>();
if (F.planned !== undefined) for (const bm of await lib.users.allBookmarks({ status: F.planned })) plannedIds.add(bm.media_id);
console.error(`listed titles with weight: ${listed.size}; planned: ${plannedIds.size}`);

// 2. Taste profile (genres + tags) from details of listed titles.
const genreScore = new Map<string, number>();
const tagScore = new Map<string, number>();
for (const { bm, w } of listed.values()) {
  const d = await lib.anime.get(bm.media.slug_url, ["genres", "tags"]);
  for (const g of d.genres ?? []) genreScore.set(g.name, (genreScore.get(g.name) ?? 0) + w);
  for (const t of d.tags ?? []) tagScore.set(t.name, (tagScore.get(t.name) ?? 0) + w * 0.4);
}
const top = (m: Map<string, number>, n: number): Array<[string, number]> => [...m].sort((a, b) => b[1] - a[1]).slice(0, n);

// 3. Candidates: newest released, not in any of the user's lists.
const allFolderIds = folders.map((f) => f.id);
const candidates: AnimeSummary[] = [];
for await (const t of lib.anime.iterate(
  {
    status: [TitleStatusId.Ongoing, TitleStatusId.Finished],
    yearMin: Number(since.slice(0, 4)),
    sortBy: "releaseDate",
    sortType: "desc",
    bookmarksExclude: allFolderIds,
    include: ["releaseDate", "rate", "rate_avg"],
  },
  { maxPages: 8 },
)) {
  if (!t.releaseDate || t.releaseDate > today || t.releaseDate < since) continue;
  if (t.type.id === 22) continue; // clips
  candidates.push(t);
}
console.error(`candidates since ${since}: ${candidates.length}`);

// 4. Score by genre/tag match.
interface Row { t: AnimeSummary; d: AnimeDetails; match: number }
const rows: Row[] = [];
for (const t of candidates.slice(0, maxDetails)) {
  const d = await lib.anime.get(t.slug_url, ["genres", "tags", "releaseDate", "rate", "rate_avg", "episodesSchedule"]);
  let match = 0;
  for (const g of d.genres ?? []) match += genreScore.get(g.name) ?? 0;
  for (const tg of d.tags ?? []) match += tagScore.get(tg.name) ?? 0;
  rows.push({ t, d, match });
}
const maxMatch = Math.max(1, ...rows.map((r) => r.match));

// 5. Rank: 60% taste match + 40% site score, only titles with enough votes.
const season = (d: string): string => (d >= "2026-10-01" ? "Осень 2026" : "Лето 2026");
const good = rows.filter((r) => r.t.rating.votes >= 30 && Number(r.t.rating.average) >= 7.5);
const scored = good.map((r) => ({ r, score: 0.6 * (Math.max(0, r.match) / maxMatch) * 100 + 0.4 * Number(r.t.rating.average) * 10 }))
  .sort((a, b) => b.score - a.score).slice(0, 50);
const md = ["# Топ-50: лето и осень 2026 под ваш вкус", "", "| # | Название | Сезон | Тип | Оценка | Жанры | Совпадение | Ссылка |", "|---|---|---|---|---|---|---|---|",
  ...scored.map(({ r, score }, i) => `| ${i + 1} | ${r.t.rus_name ?? r.t.name} | ${season(r.t.releaseDate ?? "")} | ${r.t.type.label} | ${r.t.rating.averageFormated} (${r.t.rating.votesFormated}) | ${(r.d.genres ?? []).map((g) => g.name).join(", ")} | ${Math.round((Math.max(0, r.match) / maxMatch) * 100)}% | [смотреть](${lib.episodes.watchUrl(r.t.slug_url)}) |`)].join(String.fromCharCode(10));
await mkdir(dirname(outPath), { recursive: true });
await writeFile(outPath, md);
scored.forEach(({ r, score }, i) => console.log(String(i + 1).padStart(2), season(r.t.releaseDate ?? "").padEnd(11), (r.t.rus_name ?? r.t.name).slice(0, 58).padEnd(58), r.t.rating.averageFormated.padStart(4), (Math.round((Math.max(0, r.match) / maxMatch) * 100) + "%").padStart(4), (r.d.genres ?? []).slice(0, 4).map((g) => g.name).join(",")));
