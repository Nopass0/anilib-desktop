/**
 * Main entry point: {@link AnimeLib}.
 * @module client
 */
import { readFile } from "node:fs/promises";
import { TokenStore } from "./auth.ts";
import { HttpClient, type HttpOptions } from "./http.ts";
import { parseCookies, type CookieEntry } from "./cookies.ts";
import { AnimeApi } from "./resources/anime.ts";
import { CommentsApi } from "./resources/comments.ts";
import { EpisodesApi } from "./resources/episodes.ts";
import { MetaApi } from "./resources/meta.ts";
import { UsersApi } from "./resources/users.ts";

/** Options for {@link AnimeLib.create}. */
export interface CreateOptions extends Omit<HttpOptions, "tokens" | "cookies"> {
  /** Path to a JSON file with the `localStorage["auth"]` dump or a bare token. Refreshed tokens are written back. */
  authFile?: string;
  /** Token JSON text / object (alternative to `authFile`). */
  authJson?: string | object;
  /** Path to a browser cookie export (optional). */
  cookiesFile?: string;
  /** Cookies already parsed or as JSON text (optional). */
  cookies?: CookieEntry[] | string;
}

/**
 * High-level AnimeLib client.
 * @example
 * const lib = await AnimeLib.create({ authFile: "auth.json" });
 * const page = await lib.anime.search({ q: "frieren" });
 */
export class AnimeLib {
  /** Catalog and titles. */
  readonly anime: AnimeApi;
  /** Episodes and watch links. */
  readonly episodes: EpisodesApi;
  /** Comments. */
  readonly comments: CommentsApi;
  /** Dictionaries. */
  readonly meta: MetaApi;
  /** Users, stats, bookmarks. */
  readonly users: UsersApi;

  /** @param http Configured transport (use {@link AnimeLib.create} for convenience). */
  constructor(readonly http: HttpClient) {
    this.anime = new AnimeApi(http);
    this.episodes = new EpisodesApi(http);
    this.comments = new CommentsApi(http);
    this.meta = new MetaApi(http);
    this.users = new UsersApi(http);
  }

  /**
   * Build a client from files / JSON.
   * @param options Auth sources and transport options.
   * @returns Ready client (anonymous when no auth source is given).
   */
  static async create(options: CreateOptions = {}): Promise<AnimeLib> {
    const { authFile, authJson, cookiesFile, cookies, ...rest } = options;
    let tokens: TokenStore | undefined;
    if (authFile) tokens = await TokenStore.fromFile(authFile);
    else if (authJson) tokens = TokenStore.fromJson(authJson);
    let ck: CookieEntry[] | undefined;
    if (cookiesFile) ck = parseCookies(await readFile(cookiesFile, "utf8"));
    else if (cookies) ck = typeof cookies === "string" ? parseCookies(cookies) : cookies;
    return new AnimeLib(new HttpClient({ ...rest, ...(tokens ? { tokens } : {}), ...(ck ? { cookies: ck } : {}) }));
  }

  /** @returns `true` when an access token is loaded. */
  get authorized(): boolean {
    return this.http.tokens.authorized;
  }
}
