/**
 * User profile, statistics and bookmark lists ("watching / planned / watched …").
 * @module resources/users
 */
import type { HttpClient } from "../http.ts";
import { toPage } from "./anime.ts";
import { ANIME_SITE_ID, type AuthUser, type Bookmark, type BookmarkFolder, type Page, type User, type UserStats } from "../types.ts";
import type { SortType } from "./anime.ts";

/** Sort keys for bookmark lists. */
export type BookmarkSort = "updated_at" | "created_at" | "name" | "rus_name" | "rate_avg" | "views" | "releaseDate" | "episodes_count";

/** Parameters of {@link UsersApi.bookmarks}. */
export interface BookmarksQuery {
  /** User id (default: the authenticated user). */
  userId?: number;
  /** Folder id (e.g. 21 "Watching"). Obtain ids from {@link UsersApi.folders}. */
  status: number;
  page?: number;
  sortBy?: BookmarkSort;
  sortType?: SortType;
  /** Title substring filter. */
  q?: string;
}

/** User endpoints. */
export class UsersApi {
  private meCache: AuthUser | null = null;

  /** @param http Shared transport. */
  constructor(private readonly http: HttpClient) {}

  /**
   * Profile of the authenticated user.
   * @returns Current user.
   * @throws {AuthError} when not logged in.
   */
  async me(): Promise<AuthUser> {
    if (!this.meCache) this.meCache = (await this.http.get<AuthUser>("/auth/me")).data;
    return this.meCache;
  }

  /**
   * Public profile of any user.
   * @param userId User id.
   */
  async get(userId: number): Promise<User> {
    return (await this.http.get<User>(`/user/${userId}`)).data;
  }

  /**
   * Statistics (genre/tag/type breakdown of the user's lists).
   * @param userId User id (default: authenticated user).
   */
  async stats(userId?: number): Promise<UserStats> {
    const id = userId ?? (await this.me()).id;
    return (await this.http.get<UserStats>(`/user/${id}/stats`)).data;
  }

  /**
   * Bookmark folders of a user for the anime site (with item counts).
   * @param userId User id (default: authenticated user).
   * @returns Folders where `site_ids` includes the anime site.
   */
  async folders(userId?: number): Promise<BookmarkFolder[]> {
    const id = userId ?? (await this.me()).id;
    const all = (await this.http.get<BookmarkFolder[]>(`/bookmarks/folder/${id}`)).data;
    return all.filter((f) => f.site_ids.includes(ANIME_SITE_ID));
  }

  /**
   * One page of titles in a bookmark folder. Each item has the title (`media`), the last watched
   * episode number (`meta.item_number`) and timestamps.
   * @param q Query.
   */
  async bookmarks(q: BookmarksQuery): Promise<Page<Bookmark>> {
    const userId = q.userId ?? (await this.me()).id;
    const page = q.page ?? 1;
    const res = await this.http.get<Bookmark[]>("/bookmarks", {
      user_id: userId,
      status: q.status,
      page,
      sort_by: q.sortBy,
      sort_type: q.sortType,
      q: q.q,
    });
    return toPage(res, page);
  }

  /**
   * Read every bookmark of a folder (follows all pages).
   * @param q Query without paging.
   * @returns All bookmarks.
   */
  async allBookmarks(q: Omit<BookmarksQuery, "page">): Promise<Bookmark[]> {
    const out: Bookmark[] = [];
    for (let page = 1; ; page++) {
      const p = await this.bookmarks({ ...q, page });
      out.push(...p.items);
      if (!p.hasNext || p.items.length === 0) return out;
    }
  }

  /**
   * Put a title into a bookmark folder (creates or moves the bookmark). Requires auth.
   * @param animeId Title id.
   * @param folderId Target folder id.
   */
  async setBookmark(animeId: number, folderId: number): Promise<void> {
    await this.http.post("/bookmarks", { media_type: "anime", media_id: animeId, status: folderId });
  }

  /**
   * Remove a title from the user's lists. Requires auth.
   * @param bookmarkId Id of the bookmark (`Bookmark.id`).
   */
  async removeBookmark(bookmarkId: number): Promise<void> {
    await this.http.delete(`/bookmarks/${bookmarkId}`, { media_type: "anime" });
  }
}
