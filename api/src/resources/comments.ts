/**
 * Comments of titles.
 * @module resources/comments
 */
import type { HttpClient } from "../http.ts";
import type { Comment, CommentNode, CommentsPage } from "../types.ts";

/** Parameters of {@link CommentsApi.list}. */
export interface CommentsQuery {
  /** Id of the commented entity (title id). */
  postId: number;
  /** Entity kind (default `"anime"`). */
  postType?: string;
  /** 1-based page (25 root comments per page). */
  page?: number;
  /** Sorting field accepted by the server (e.g. `"id"`, `"votes"`). */
  sortBy?: string;
  sortType?: "asc" | "desc";
}

/**
 * Attach replies to their root comments.
 * @param page Page returned by {@link CommentsApi.list}.
 * @returns Root comments with `children` populated (replies are flat under their root).
 */
export function buildCommentTree(page: Pick<CommentsPage, "root" | "replies">): CommentNode[] {
  const nodes = new Map<number, CommentNode>();
  for (const c of [...page.root, ...page.replies]) nodes.set(c.id, { ...c, children: [] });
  const roots: CommentNode[] = [];
  for (const c of page.root) {
    const n = nodes.get(c.id);
    if (n) roots.push(n);
  }
  for (const c of page.replies) {
    const n = nodes.get(c.id);
    const parent = c.parent_comment !== null ? nodes.get(c.parent_comment) : undefined;
    const root = c.root_id !== null ? nodes.get(c.root_id) : undefined;
    if (n) (parent ?? root)?.children.push(n);
  }
  return roots;
}

/** Strip HTML tags from a comment body. */
export function commentText(c: Pick<Comment, "comment">): string {
  return c.comment.replace(/<br\s*\/?>/g, "\n").replace(/<[^>]+>/g, "").replace(/&nbsp;/g, " ").replace(/&quot;/g, '"').replace(/&amp;/g, "&").replace(/&lt;/g, "<").replace(/&gt;/g, ">").trim();
}

/** Comment endpoints. */
export class CommentsApi {
  /** @param http Shared transport. */
  constructor(private readonly http: HttpClient) {}

  /**
   * Fetch one page of comments.
   * @param q Query.
   * @returns Root comments plus their replies.
   */
  async list(q: CommentsQuery): Promise<CommentsPage> {
    const page = q.page ?? 1;
    const res = await this.http.get<{ root: Comment[]; replies: Comment[] }>("/comments", {
      post_id: q.postId,
      post_type: q.postType ?? "anime",
      page,
      sort_by: q.sortBy,
      sort_type: q.sortType,
    });
    return { root: res.data.root, replies: res.data.replies, page, hasNext: res.meta?.has_next_page ?? false };
  }

  /**
   * Fetch several pages of comments.
   * @param q Query (its `page` is the first page).
   * @param maxPages Number of pages to read (default 1).
   * @returns Merged root and reply lists.
   */
  async listMany(q: CommentsQuery, maxPages = 1): Promise<CommentsPage> {
    const out: CommentsPage = { root: [], replies: [], page: q.page ?? 1, hasNext: true };
    for (let i = 0; i < maxPages && out.hasNext; i++) {
      const p = await this.list({ ...q, page: (q.page ?? 1) + i });
      out.root.push(...p.root);
      out.replies.push(...p.replies);
      out.hasNext = p.hasNext;
      out.page = p.page;
    }
    return out;
  }
}
