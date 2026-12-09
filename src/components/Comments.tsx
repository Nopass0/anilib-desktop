/**
 * Comments / discussion of a title or an episode: sorting, nested replies (collapsed), votes,
 * relative time, "load more". HTML bodies are converted to safe plain text.
 * @module components/Comments
 */
import { useInfiniteQuery } from "@tanstack/react-query";
import { ChevronDown, MessageSquare, ThumbsDown, ThumbsUp } from "lucide-react";
import { useMemo, useState, type ReactNode } from "react";
import { timeAgo } from "../lib/format";
import { ipc } from "../lib/ipc";
import type { Comment } from "../lib/types";
import { useContextMenu } from "../state/contextMenu";
import { EmptyState, Segmented, Skeleton } from "./ui";

const AVATAR_TONES = ["#6b7cff", "#a36bff", "#ff6ea9", "#3ac6c9", "#f5a254", "#66c989"] as const;

function avatarColor(name: string): string {
  let h = 0;
  for (let i = 0; i < name.length; i++) h = (h * 31 + name.charCodeAt(i)) | 0;
  return AVATAR_TONES[Math.abs(h) % AVATAR_TONES.length] ?? AVATAR_TONES[0];
}

/**
 * Converts comment HTML into plain text (paragraphs/line breaks preserved, tags removed).
 * @param html Comment HTML.
 * @returns Plain text.
 */
export function htmlToText(html: string): string {
  const withBreaks = html.replace(/<br\s*\/?>/gi, "\n").replace(/<\/(p|div|li|blockquote)>/gi, "\n");
  const doc = new DOMParser().parseFromString(withBreaks, "text/html");
  return (doc.body.textContent ?? "").replace(/\n{3,}/g, "\n\n").trim();
}

/**
 * Groups flat replies under their root comment.
 * @param replies Replies.
 * @returns Map root id → replies (oldest first).
 */
export function groupReplies(replies: readonly Comment[]): Map<number, Comment[]> {
  const m = new Map<number, Comment[]>();
  for (const r of replies) {
    const root = r.root_id ?? r.parent_comment;
    if (root === null) continue;
    m.set(root, [...(m.get(root) ?? []), r]);
  }
  for (const list of m.values()) list.sort((a, b) => a.created_at.localeCompare(b.created_at));
  return m;
}

/**
 * One comment.
 * @param props.c Comment.
 * @param props.reply Render as a reply.
 */
function CommentItem({ c, reply = false }: { c: Comment; reply?: boolean }): ReactNode {
  const text = useMemo(() => htmlToText(c.comment), [c.comment]);
  const ctx = useContextMenu();
  const username = c.user?.username ?? "Пользователь";
  const initial = (username.trim().charAt(0) || "П").toUpperCase();
  return (
    <div
      className={`comment ${reply ? "reply" : ""}`}
      onContextMenu={ctx.handler(() => [
        { label: "Копировать текст", icon: "copy", run: () => ctx.copy(text) },
        ...(c.user ? [{ label: `Копировать ник «${c.user.username}»`, icon: "user" as const, run: () => ctx.copy(c.user?.username ?? "") }] : []),
      ])}
    >
      <span className="comment-avatar avatar-initial" style={{ background: avatarColor(username) }} aria-hidden>
        {initial}
      </span>
      <div className="comment-body">
        <div className="comment-head">
          <b>{c.user?.username ?? "Пользователь"}</b>
          <span className="dim">{timeAgo(c.created_at)}</span>
        </div>
        <div className="comment-text">{text}</div>
        {c.votes && (
          <div className="comment-votes dim">
            <ThumbsUp size={12} /> {c.votes.up}
            <ThumbsDown size={12} style={{ marginLeft: 8 }} /> {c.votes.down}
          </div>
        )}
      </div>
    </div>
  );
}

/**
 * Comment thread with collapsible replies.
 * @param props.c Root comment.
 * @param props.replies Its replies.
 */
function Thread({ c, replies }: { c: Comment; replies: Comment[] }): ReactNode {
  const [open, setOpen] = useState(false);
  return (
    <div className="thread">
      <CommentItem c={c} />
      {replies.length > 0 && (
        <button className="btn ghost sm thread-toggle" onClick={() => setOpen((o) => !o)}>
          <ChevronDown size={13} style={{ transform: open ? "rotate(180deg)" : undefined, transition: "transform .2s" }} />
          {open ? "Скрыть ответы" : `Ответы: ${replies.length}`}
        </button>
      )}
      {open && replies.map((r) => <CommentItem key={r.id} c={r} reply />)}
    </div>
  );
}

/** Props. */
export interface CommentsProps {
  postId: number;
  postType: "anime" | "episodes";
  /** Empty-state text. */
  emptyText?: string;
  /** Defer fetching comments until the user clicks "Показать комментарии". */
  lazy?: boolean;
}

/**
 * Comments component.
 * @param props Component props.
 */
export function Comments({ postId, postType, emptyText = "Комментариев пока нет", lazy = true }: CommentsProps): ReactNode {
  const [opened, setOpened] = useState(!lazy);
  const [sort, setSort] = useState<"best" | "new">("best");
  const q = useInfiniteQuery({
    queryKey: ["comments", postType, postId, sort],
    queryFn: ({ pageParam }) => ipc.comments(postId, postType, pageParam, sort),
    initialPageParam: 1,
    getNextPageParam: (last) => (last.hasNext ? last.page + 1 : undefined),
    enabled: opened,
    staleTime: 5 * 60_000,
  });
  if (!opened) {
    return (
      <div className="row" style={{ gap: 10 }}>
        <button type="button" className="btn sm" onClick={() => setOpened(true)}>
          <MessageSquare size={14} /> Показать комментарии
        </button>
        <span className="dim" style={{ fontSize: 12 }}>
          Загрузка по требованию ускоряет открытие страницы
        </span>
      </div>
    );
  }
  const pages = q.data?.pages ?? [];
  const roots = pages.flatMap((p) => p.root);
  const replies = groupReplies(pages.flatMap((p) => p.replies));
  return (
    <div className="comments">
      <div className="row" style={{ marginBottom: 10 }}>
        <Segmented<"best" | "new">
          label="Сортировка"
          value={sort}
          onChange={setSort}
          options={[
            { value: "best", label: "Лучшие" },
            { value: "new", label: "Новые" },
          ]}
        />
      </div>
      {q.isPending &&
        Array.from({ length: 4 }, (_, i) => (
          <div key={i} className="comment">
            <Skeleton w={30} h={30} radius={999} />
            <div className="stack" style={{ gap: 6, flex: 1 }}>
              <Skeleton h={10} w="30%" line />
              <Skeleton h={10} w="90%" line />
              <Skeleton h={10} w="70%" line />
            </div>
          </div>
        ))}
      {q.isError && <div className="dim">Не удалось загрузить комментарии: {q.error.message}</div>}
      {q.isSuccess && roots.length === 0 && <EmptyState icon={MessageSquare} title={emptyText} />}
      {roots.map((c) => (
        <Thread key={c.id} c={c} replies={replies.get(c.id) ?? []} />
      ))}
      {q.hasNextPage && (
        <button className="btn sm" disabled={q.isFetchingNextPage} onClick={() => void q.fetchNextPage()} style={{ marginTop: 8 }}>
          {q.isFetchingNextPage ? "Загружаю…" : "Показать ещё"}
        </button>
      )}
    </div>
  );
}
