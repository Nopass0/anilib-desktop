/**
 * Personal report: builds a taste profile from the user's lists (watched / watching / favourites /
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
const outPath = arg("out", "out/report.md");
const maxDetails = Number(arg("max", "150"));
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

// 5. Render markdown.
const rate = (t: AnimeSummary): string => (t.rating.votes >= 10 && Number(t.rating.average) > 0 ? `${t.rating.averageFormated} (${t.rating.votesFormated})` : "— (мало оценок)");
const line = (r: Row, i: number): string => {
  const t = r.t;
  const genres = (r.d.genres ?? []).map((g) => g.name).join(", ");
  const next = r.d.episodes_schedule?.[0];
  return `| ${i + 1} | [${t.rus_name ?? t.name}](${lib.episodes.titleUrl(t.slug_url)}) <br><sub>${t.eng_name ?? t.name}</sub> | ${t.type.label} | ${t.status.label} | ${t.releaseDate} | ${rate(t)} | ${genres} | ${Math.round((Math.max(0, r.match) / maxMatch) * 100)}% | ${next ? `след. серия №${next.number}: ${next.airing_at.slice(0, 10)}` : ""} | [▶](${lib.episodes.watchUrl(t.slug_url)}) · [обложка](${t.cover.default}) |`;
};
const head = "| # | Название | Тип | Статус | Выход | Оценка | Жанры | Совпадение | Расписание | Ссылки |\n|---|---|---|---|---|---|---|---|---|---|";

const byDate = [...rows].sort((a, b) => (b.t.releaseDate ?? "").localeCompare(a.t.releaseDate ?? ""));
const byMatch = [...rows].filter((r) => r.t.rating.votes >= 30 || r.t.status.id === 1).sort((a, b) => b.match - a.match || b.t.rating.votes - a.t.rating.votes);

const md = [
  `# Свежие тайтлы для ${me.username}`,
  ``,
  `Сгенерировано ${today} библиотекой animelib-api. Период выхода: ${since} … ${today}. Исключены тайтлы, уже лежащие в ваших списках.`,
  ``,
  `## Профиль вкуса`,
  `Строится по спискам: любимые ×3, просмотрено ×1.5, смотрю ×1, брошено ×−1.5 (всего ${listed.size} тайтлов).`,
  `Личные оценки (\`rating.user\`) API для ваших тайтлов не отдал — оценок на сайте у вас, судя по всему, нет, поэтому вес даёт принадлежность к спискам.`,
  ``,
  `**Жанры:** ${top(genreScore, 10).map(([g, s]) => `${g} (${s.toFixed(1)})`).join(", ")}`,
  ``,
  `**Теги:** ${top(tagScore, 10).map(([g]) => g).join(", ")}`,
  ``,
  `## Лучшее совпадение с вашим вкусом`,
  head,
  ...byMatch.slice(0, 40).map(line),
  ``,
  `## Все свежие релизы по дате выхода (${byDate.length})`,
  head,
  ...byDate.map(line),
  ``,
].join("\n");

await mkdir(dirname(outPath), { recursive: true });
await writeFile(outPath, md);
console.log(`written ${outPath}: ${rows.length} titles`);
console.log("\nTop genres:", top(genreScore, 8).map(([g, s]) => `${g} ${s.toFixed(1)}`).join(", "));
console.log("\nTop matches:");
for (const r of byMatch.slice(0, 15)) console.log(` ${r.t.releaseDate} ${(r.t.rus_name ?? r.t.name).slice(0, 60).padEnd(60)} ${rate(r.t).padEnd(16)} match ${Math.round((Math.max(0, r.match) / maxMatch) * 100)}%`);
