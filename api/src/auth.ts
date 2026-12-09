/**
 * Authentication: the site uses OAuth2 (authorization code + PKCE, client_id=1) and keeps the resulting
 * token pair in `localStorage["auth"]`. The API accepts it as `Authorization: Bearer <access_token>`;
 * browser cookies alone do NOT authorise API calls.
 * @module auth
 */
import { readFile, writeFile } from "node:fs/promises";
import { createHash, randomBytes } from "node:crypto";
import { AnimeLibError } from "./errors.ts";
import type { OAuthToken } from "./types.ts";

/** Default OAuth client id used by the official web client. */
export const OAUTH_CLIENT_ID = "1";
/** Auth server that hosts the login/consent pages. */
export const AUTH_SERVER = "https://auth.lib.social";

/** Callback fired when the token pair changes (e.g. after refresh) so it can be persisted. */
export type TokenListener = (token: OAuthToken) => void | Promise<void>;

/**
 * Find a token object inside arbitrary JSON (the raw `localStorage["auth"]` value, the `token`
 * sub-object, or a bare token).
 * @param raw JSON text or parsed object.
 * @returns Normalised token.
 * @throws {AnimeLibError} when no `access_token` is found.
 */
export function parseToken(raw: string | object): OAuthToken {
  const root: unknown = typeof raw === "string" ? JSON.parse(raw) : raw;
  const find = (o: unknown): Record<string, unknown> | null => {
    if (!o || typeof o !== "object") return null;
    const rec = o as Record<string, unknown>;
    if (typeof rec["access_token"] === "string") return rec;
    for (const v of Object.values(rec)) {
      const f = find(v);
      if (f) return f;
    }
    return null;
  };
  const t = find(root);
  if (!t) throw new AnimeLibError("No access_token found in the supplied auth JSON");
  return {
    token_type: String(t["token_type"] ?? "Bearer"),
    expires_in: Number(t["expires_in"] ?? 0),
    access_token: String(t["access_token"]),
    refresh_token: String(t["refresh_token"] ?? ""),
    timestamp: Number(t["timestamp"] ?? Date.now()),
  };
}

/**
 * Holds the OAuth token pair and tells when it must be refreshed.
 */
export class TokenStore {
  private listeners: TokenListener[] = [];

  /** @param token Initial token pair (or `null` for anonymous access). */
  constructor(public token: OAuthToken | null = null) {}

  /**
   * Create a store from the JSON copied out of the browser's `localStorage["auth"]`.
   * @param raw JSON text or parsed object.
   */
  static fromJson(raw: string | object): TokenStore {
    return new TokenStore(parseToken(raw));
  }

  /**
   * Create a store from a JSON file (the `localStorage["auth"]` dump or a saved token).
   * @param path File path.
   */
  static async fromFile(path: string): Promise<TokenStore> {
    const store = TokenStore.fromJson(await readFile(path, "utf8"));
    store.onChange(async (t) => {
      // keep the original structure when possible: write a minimal normalised file
      await writeFile(path, JSON.stringify({ token: t }, null, 2));
    });
    return store;
  }

  /** @returns `true` when a token is present. */
  get authorized(): boolean {
    return this.token !== null;
  }

  /**
   * Whether the access token is expired (or expires within `skewMs`).
   * @param skewMs Safety margin in milliseconds (default 60 s).
   */
  isExpired(skewMs = 60_000): boolean {
    if (!this.token || !this.token.expires_in) return false;
    return this.token.timestamp + this.token.expires_in * 1000 - skewMs <= Date.now();
  }

  /**
   * Replace the token and notify listeners.
   * @param token New token pair.
   */
  async set(token: OAuthToken): Promise<void> {
    this.token = token;
    for (const l of this.listeners) await l(token);
  }

  /**
   * Subscribe to token changes.
   * @param listener Callback.
   */
  onChange(listener: TokenListener): void {
    this.listeners.push(listener);
  }
}

/** PKCE material for a manual OAuth login. */
export interface PkceChallenge {
  verifier: string;
  challenge: string;
  state: string;
}

/**
 * Generate PKCE verifier/challenge/state.
 * @returns Fresh PKCE material.
 */
export function createPkce(): PkceChallenge {
  const verifier = randomBytes(64).toString("base64url");
  const challenge = createHash("sha256").update(verifier).digest("base64url");
  return { verifier, challenge, state: randomBytes(20).toString("hex") };
}

/**
 * Build the URL the user must open in a browser to log in and obtain an authorization `code`.
 * @param redirectUri Must be a registered callback, normally `https://v4.animelib.org/ru/front/auth/oauth/callback`.
 * @param pkce PKCE material from {@link createPkce}.
 * @returns Authorization URL.
 */
export function buildAuthorizeUrl(redirectUri: string, pkce: PkceChallenge): string {
  const u = new URL("/auth/oauth/authorize", AUTH_SERVER);
  u.searchParams.set("scope", "");
  u.searchParams.set("client_id", OAUTH_CLIENT_ID);
  u.searchParams.set("response_type", "code");
  u.searchParams.set("redirect_uri", redirectUri);
  u.searchParams.set("state", pkce.state);
  u.searchParams.set("code_challenge", pkce.challenge);
  u.searchParams.set("code_challenge_method", "S256");
  u.searchParams.set("prompt", "consent");
  return u.toString();
}
