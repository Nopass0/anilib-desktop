#!/usr/bin/env bun
/**
 * Console interface to AnimeLib.
 *
 * Usage: `bun run src/cli.ts <command> [args] [--flag=value]`
 * Auth is picked up from `./auth.json` when it exists (override with `--auth=path`).
 * @module cli
 */
import { existsSync } from "node:fs";
import { AnimeLib } from "./client.ts";
import { docToText } from "./types.ts";
import { commentText } from "./resources/comments.ts";
import type { CatalogFilter, SortBy } from "./resources/anime.ts";

const [cmd, ...rest] = process.argv.slice(2);
const flags = new Map<string, string>();
const pos: string[] = [];
for (const a of rest) {
  const m = /^--([^=]+)(?:=(.*))?$/.exec(a);
  if (m) flags.set(m[1]!, m[2] ?? "1");
  else pos.push(a);
}
const num = (k: string): number | undefined => (flags.has(k) ? Number(flags.get(k)) : undefined);
const list = (k: string): number[] | undefined => flags.get(k)?.split(",").map(Number);

const HELP = `animelib CLI
  search [text] [--status=1,2] [--types=16] [--genres=Фэнтези,Драма] [--exclude-genres=..] [--year-min=] [--year-max=]
         [--sort=rate_avg|rating_score|views|releaseDate|last_episode_at|created_at|name|rus_name] [--asc] [--page=1] [--pages=1]
         [--rating-min=] [--votes-min=] [--episodes-min=] [--episodes-max=]
  show <slug_url|id>        full info + description
  episodes <id>             episode list with watch links
  comments <id> [--page=1]  comments of a title
  genres                    genre dictionary
  folders | list <folderId> your bookmark folders / titles in a folder (needs auth)
  status: 1 ongoing, 2 finished, 3 announced; types: 16 TV, 17 movie, 20 OVA, 21 ONA`;

const authFile = flags.get("auth") ?? (existsSync("auth.json") ? "auth.json" : undefined);
const lib = await AnimeLib.create(authFile ? { authFile } : {});

/** Print one catalog row. */
const row = (t: { id: number; rus_name: string | null; name: string; type: { label: string }; status: { label: string }; releaseDateString: string; rating: { averageFormated: string; votesFormated: string }; slug_url: string }): string =>
  `${String(t.id).padStart(6)}  ${(t.rus_name ?? t.name).slice(0, 52).padEnd(52)} ${t.type.label.padEnd(10)} ${t.status.label.padEnd(10)} ${t.releaseDateString.padEnd(18)} ★${t.rating.averageFormated} (${t.rating.votesFormated})  ${t.slug_url}`;

switch (cmd) {
  case "search": {
    const filter: CatalogFilter = {
      q: pos.join(" ") || undefined,
      page: num("page") ?? 1,
      sortBy: flags.get("sort") as SortBy | undefined,
      sortType: flags.has("asc") ? "asc" : flags.has("sort") ? "desc" : undefined,
      status: list("status"),
      types: list("types"),
      yearMin: num("year-min"),
      yearMax: num("year-max"),
      ratingMin: num("rating-min"),
      votesMin: num("votes-min"),
      episodesMin: num("episodes-min"),
      episodesMax: num("episodes-max"),
      include: ["rate", "rate_avg"],
    };
    if (flags.has("genres")) filter.genres = await lib.meta.genreIds(flags.get("genres")!.split(","));
    if (flags.has("exclude-genres")) filter.genresExclude = await lib.meta.genreIds(flags.get("exclude-genres")!.split(","));
    for await (const p of lib.anime.pages(filter, { maxPages: num("pages") ?? 1 })) {
      console.log(`# page ${p.page}${p.hasNext ? " (more)" : ""}`);
      for (const t of p.items) console.log(row(t));
    }
    break;
  }
  case "show": {
    const d = await lib.anime.get(pos[0] ?? "");
    console.log(`${d.rus_name ?? d.name} / ${d.eng_name ?? ""} / ${d.name}\n${d.type.label}, ${d.status.label}, ${d.ageRestriction.label}, ${d.releaseDateString}`);
    console.log(`★ ${d.rating.averageFormated} (${d.rating.votesFormated})`);
    console.log(`Жанры: ${d.genres?.map((g) => g.name).join(", ")}\nТеги: ${d.tags?.map((g) => g.name).join(", ")}\nСтудия: ${d.publisher?.map((g) => g.name).join(", ")}`);
    console.log(`Обложка: ${d.cover.default}\nСтраница: ${lib.episodes.titleUrl(d.slug_url)}\nСмотреть: ${lib.episodes.watchUrl(d.slug_url)}\n\n${docToText(d.summary)}`);
    break;
  }
  case "episodes": {
    const slug = pos[0] ?? "";
    const id = Number(slug);
    const d = await lib.anime.get(id);
    for (const e of await lib.episodes.list(id)) console.log(`s${e.season} e${e.number.padStart(3)}  ${e.created_at.slice(0, 10)}  ${e.name}  ${lib.episodes.watchUrl(d.slug_url, e.id)}`);
    break;
  }
  case "comments": {
    const p = await lib.comments.list({ postId: Number(pos[0]), page: num("page") ?? 1 });
    for (const c of p.root) console.log(`[${c.user.username}] 👍${c.votes.up} 👎${c.votes.down}: ${commentText(c).slice(0, 200)}`);
    break;
  }
  case "genres":
    for (const g of await lib.meta.genres()) console.log(`${String(g.id).padStart(4)} ${g.name}`);
    break;
  case "folders":
    for (const f of await lib.users.folders()) console.log(`${f.id}\t${f.name}\t${f.count}`);
    break;
  case "list": {
    for (const b of await lib.users.allBookmarks({ status: Number(pos[0]), sortBy: "updated_at", sortType: "desc" }))
      console.log(`${String(b.media_id).padStart(6)}  ${(b.media.rus_name ?? b.media.name).slice(0, 55).padEnd(55)} серия ${b.meta.item_number ?? "-"}  ${b.updated_at.slice(0, 10)}`);
    break;
  }
  default:
    console.log(HELP);
}
