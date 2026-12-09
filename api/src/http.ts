/**
 * Low-level HTTP transport: headers, auth, throttling, retries, error mapping.
 * @module http
 */
import { ApiError, AuthError, BlockedError, NetworkError, ValidationError } from "./errors.ts";
import { TokenStore, OAUTH_CLIENT_ID } from "./auth.ts";
import { buildQuery, type QueryParams } from "./query.ts";
import { cookieHeader, type CookieEntry } from "./cookies.ts";
import { ANIME_SITE_ID, type OAuthToken, type PageMeta } from "./types.ts";

/** Browser-like UA; DDoS-Guard rejects requests without a realistic one. */
export const DEFAULT_USER_AGENT =
  "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0.0.0 Safari/537.36";

/** Client configuration. */
export interface HttpOptions {
  /** API root. Default `https://api.cdnlibs.org/api`. */
  baseUrl?: string;
  /** Web site origin used for `Origin`/`Referer` and watch links. Default `https://v5.animelib.org`. */
  siteUrl?: string;
  /** `Site-Id` header. Default 5 (anime). */
  siteId?: number;
  /** User-Agent. */
  userAgent?: string;
  /** Token store for authenticated calls. */
  tokens?: TokenStore;
  /** Browser cookies (forwarded only to the site host, never required for API calls). */
  cookies?: CookieEntry[];
  /** Minimal delay between requests in ms (default 300). */
  minIntervalMs?: number;
  /** Retries on 429/5xx/network errors (default 6). */
  retries?: number;
  /** Per-request timeout in ms (default 30000). */
  timeoutMs?: number;
  /** Custom `fetch` (for tests). */
  fetch?: typeof fetch;
}

/** Parsed API envelope. */
export interface ApiResponse<T> {
  data: T;
  meta?: PageMeta;
  links?: { next?: string | null; prev?: string | null; first?: string | null; last?: string | null };
}

/** HTTP verbs used by the API. */
export type Method = "GET" | "POST" | "PUT" | "DELETE" | "PATCH";

const sleep = (ms: number): Promise<void> => new Promise((r) => setTimeout(r, ms));

/**
 * HTTP client for `api.cdnlibs.org`.
 */
export class HttpClient {
  readonly baseUrl: string;
  readonly siteUrl: string;
  readonly siteId: number;
  readonly userAgent: string;
  readonly tokens: TokenStore;
  readonly cookies: CookieEntry[];
  private readonly minIntervalMs: number;
  private readonly retries: number;
  private readonly timeoutMs: number;
  private readonly fetchImpl: typeof fetch;
  private lastRequestAt = 0;
  private queue: Promise<unknown> = Promise.resolve();
  private refreshing: Promise<void> | null = null;

  /** @param options Client configuration. */
  constructor(options: HttpOptions = {}) {
    this.baseUrl = (options.baseUrl ?? "https://api.cdnlibs.org/api").replace(/\/$/, "");
    this.siteUrl = (options.siteUrl ?? "https://v5.animelib.org").replace(/\/$/, "");
    this.siteId = options.siteId ?? ANIME_SITE_ID;
    this.userAgent = options.userAgent ?? DEFAULT_USER_AGENT;
    this.tokens = options.tokens ?? new TokenStore(null);
    this.cookies = options.cookies ?? [];
    this.minIntervalMs = options.minIntervalMs ?? 300;
    this.retries = options.retries ?? 6;
    this.timeoutMs = options.timeoutMs ?? 30_000;
    this.fetchImpl = options.fetch ?? fetch;
  }

  /**
   * Perform a GET request.
   * @param path Path relative to the API root, e.g. `/anime`.
   * @param query Query parameters.
   * @returns Parsed envelope.
   */
  get<T>(path: string, query?: QueryParams): Promise<ApiResponse<T>> {
    return this.request<T>("GET", path, { query });
  }

  /**
   * Perform a POST request with a JSON body.
   * @param path API path.
   * @param body JSON-serialisable body.
   */
  post<T>(path: string, body?: unknown): Promise<ApiResponse<T>> {
    return this.request<T>("POST", path, { body });
  }

  /**
   * Perform a PUT request with a JSON body.
   * @param path API path.
   * @param body JSON-serialisable body.
   */
  put<T>(path: string, body?: unknown): Promise<ApiResponse<T>> {
    return this.request<T>("PUT", path, { body });
  }

  /**
   * Perform a DELETE request.
   * @param path API path.
   * @param query Query parameters.
   */
  delete<T>(path: string, query?: QueryParams): Promise<ApiResponse<T>> {
    return this.request<T>("DELETE", path, { query });
  }

  /**
   * Core request routine with serialisation (rate limiting), retry and token refresh.
   * @param method HTTP method.
   * @param path API path.
   * @param opts Query and/or body.
   * @throws {AuthError | ValidationError | BlockedError | ApiError | NetworkError}
   */
  async request<T>(
    method: Method,
    path: string,
    opts: { query?: QueryParams | undefined; body?: unknown; auth?: boolean } = {},
  ): Promise<ApiResponse<T>> {
    const run = async (): Promise<ApiResponse<T>> => {
      await this.throttle();
      return this.attempt<T>(method, path, opts, 0, false);
    };
    const p = this.queue.then(run, run);
    this.queue = p.catch(() => undefined);
    return p;
  }

  private async throttle(): Promise<void> {
    const wait = this.lastRequestAt + this.minIntervalMs - Date.now();
    if (wait > 0) await sleep(wait);
    this.lastRequestAt = Date.now();
  }

  private buildHeaders(hasBody: boolean): Record<string, string> {
    const h: Record<string, string> = {
      "Site-Id": String(this.siteId),
      "User-Agent": this.userAgent,
      Accept: "application/json",
      Origin: this.siteUrl,
      Referer: this.siteUrl + "/",
    };
    if (hasBody) h["Content-Type"] = "application/json";
    const t = this.tokens.token;
    if (t) h["Authorization"] = `Bearer ${t.access_token}`;
    const host = new URL(this.siteUrl).hostname;
    const ck = cookieHeader(this.cookies, host);
    if (ck) h["Cookie"] = ck;
    return h;
  }

  private async attempt<T>(
    method: Method,
    path: string,
    opts: { query?: QueryParams | undefined; body?: unknown },
    n: number,
    refreshed: boolean,
  ): Promise<ApiResponse<T>> {
    if (this.tokens.token && this.tokens.isExpired() && this.tokens.token.refresh_token && !refreshed) {
      await this.refreshToken();
      refreshed = true;
    }
    const qs = buildQuery(opts.query);
    const url = `${this.baseUrl}${path}${qs ? "?" + qs : ""}`;
    let res: Response;
    try {
      res = await this.fetchImpl(url, {
        method,
        headers: this.buildHeaders(opts.body !== undefined),
        body: opts.body !== undefined ? JSON.stringify(opts.body) : undefined,
        signal: AbortSignal.timeout(this.timeoutMs),
      });
    } catch (e) {
      if (n < this.retries) {
        await sleep(500 * 2 ** n);
        return this.attempt<T>(method, path, opts, n + 1, refreshed);
      }
      throw new NetworkError(`Network failure for ${method} ${url}`, { cause: e });
    }

    const text = await res.text();
    let body: unknown = text;
    try {
      body = text ? JSON.parse(text) : null;
    } catch {
      /* keep raw text (HTML from DDoS-Guard etc.) */
    }

    if (res.ok) return body as ApiResponse<T>;

    if ((res.status === 429 || res.status >= 500) && n < this.retries) {
      const ra = Number(res.headers.get("retry-after"));
      await sleep(Math.min(30_000, ra > 0 ? ra * 1000 : 1500 * 2 ** n));
      return this.attempt<T>(method, path, opts, n + 1, refreshed);
    }
    if (res.status === 401 && this.tokens.token?.refresh_token && !refreshed) {
      await this.refreshToken();
      return this.attempt<T>(method, path, opts, n, true);
    }

    const toast = (body as { data?: { toast?: { message?: string } } } | null)?.data?.toast?.message;
    const msg = toast ?? (body as { message?: string } | null)?.message ?? `HTTP ${res.status}`;
    if (res.status === 403 && typeof body === "string" && body.includes("<")) {
      throw new BlockedError("Blocked by DDoS-Guard (HTML 403). Check User-Agent / slow down.", 403, url, body.slice(0, 200));
    }
    if (res.status === 401) throw new AuthError(msg, 401, url, body);
    if (res.status === 422) throw new ValidationError(`Validation failed: ${JSON.stringify((body as { data?: unknown })?.data)}`, 422, url, body);
    throw new ApiError(msg, res.status, url, body);
  }

  /**
   * Exchange the refresh token for a new pair (`POST /auth/oauth/token`).
   * Concurrent callers share one refresh.
   * @throws {AuthError} if refresh fails.
   */
  async refreshToken(): Promise<void> {
    if (this.refreshing) return this.refreshing;
    const old = this.tokens.token;
    if (!old?.refresh_token) throw new AuthError("No refresh token available", 401, this.baseUrl, null);
    this.refreshing = (async () => {
      const res = await this.fetchImpl(`${this.baseUrl}/auth/oauth/token`, {
        method: "POST",
        headers: { ...this.buildHeaders(true), Authorization: "" },
        body: JSON.stringify({ grant_type: "refresh_token", client_id: OAUTH_CLIENT_ID, refresh_token: old.refresh_token, scope: "" }),
      });
      const j = (await res.json().catch(() => null)) as Partial<OAuthToken> | null;
      if (!res.ok || !j?.access_token) throw new AuthError("Token refresh failed", res.status, this.baseUrl, j);
      await this.tokens.set({
        token_type: j.token_type ?? "Bearer",
        expires_in: j.expires_in ?? 0,
        access_token: j.access_token,
        refresh_token: j.refresh_token ?? old.refresh_token,
        timestamp: Date.now(),
      });
    })().finally(() => {
      this.refreshing = null;
    });
    return this.refreshing;
  }
}
