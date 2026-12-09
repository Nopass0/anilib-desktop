/**
 * "My lists": folder tabs with counts, search, sort, infinite grid and per-card move/remove menu.
 * @module pages/ListsPage
 */
import { useInfiniteQuery, useQuery, useQueryClient } from "@tanstack/react-query";
import { Bookmark, FolderInput, LogIn, MoreHorizontal, Trash2 } from "lucide-react";
import { useEffect, useState, type ReactNode } from "react";
import { useSearchParams } from "react-router-dom";
import { useDebounced } from "../components/SearchBox";
import { AnimeCard } from "../components/AnimeCard";
import { CardSkeletons, EmptyState, Menu, MenuItem, Sentinel } from "../components/ui";
import { ipc, toAppError } from "../lib/ipc";
import type { Bookmark as BookmarkT, BookmarkFolder } from "../lib/types";
import { useAuth } from "../state/auth";
import { useToast } from "../state/toast";

/** Sort options for bookmarks. */
const SORTS = [
  { value: "updated_at", label: "Недавно изменённые" },
  { value: "created_at", label: "Недавно добавленные" },
  { value: "rate_avg", label: "По рейтингу" },
  { value: "rus_name", label: "По названию" },
] as const;

/**
 * Per-card actions (move to another folder / remove).
 * @param props.bookmark Bookmark.
 * @param props.folders All folders.
 */
function CardActions({ bookmark, folders }: { bookmark: BookmarkT; folders: BookmarkFolder[] }): ReactNode {
  const qc = useQueryClient();
  const toast = useToast();
  /** Runs a mutation and refreshes lists. */
  const run = async (fn: () => Promise<void>, ok: string): Promise<void> => {
    try {
      await fn();
      toast.show(ok, "success");
      await qc.invalidateQueries({ queryKey: ["bookmarks"] });
      await qc.invalidateQueries({ queryKey: ["folders"] });
    } catch (e) {
      toast.show(toAppError(e).message, "error");
    }
  };
  return (
    <div onClick={(e) => e.stopPropagation()} style={{ position: "absolute", top: 6, right: 6, zIndex: 3 }}>
      <Menu
        align="right"
        trigger={(toggle) => (
          <button className="btn icon-btn sm glass" aria-label="Действия" onClick={toggle}>
            <MoreHorizontal size={15} />
          </button>
        )}
      >
        {(close) => (
          <>
            <div className="menu-label">
              <FolderInput size={11} /> Переместить
            </div>
            {folders
              .filter((f) => f.id !== bookmark.status)
              .map((f) => (
                <MenuItem key={f.id} onClick={() => (close(), void run(() => ipc.setBookmark(bookmark.media.slug_url, f.id), `Перемещено в «${f.name}»`))}>
                  <span className="row" style={{ gap: 8 }}>
                    <span className="dot" style={{ background: f.color ?? "var(--accent)" }} />
                    {f.name}
                  </span>
                </MenuItem>
              ))}
            <div className="menu-sep" />
            <MenuItem icon={Trash2} onClick={() => (close(), void run(() => ipc.removeBookmark(bookmark.id), "Удалено"))}>
              Удалить из списков
            </MenuItem>
          </>
        )}
      </Menu>
    </div>
  );
}

/**
 * Lists page.
 */
export default function ListsPage(): ReactNode {
  const { user, setDialogOpen } = useAuth();
  const [params, setParams] = useSearchParams();
  const [q, setQ] = useState("");
  const [sort, setSort] = useState<string>("updated_at");
  const dq = useDebounced(q.trim(), 300);
  const folders = useQuery({ queryKey: ["folders"], queryFn: ipc.folders, enabled: !!user });
  const folderId = Number(params.get("folder")) || folders.data?.[0]?.id || 0;

  useEffect(() => {
    if (!params.get("folder") && folders.data?.[0]) setParams({ folder: String(folders.data[0].id) }, { replace: true });
  }, [folders.data, params, setParams]);

  const list = useInfiniteQuery({
    queryKey: ["bookmarks", folderId, sort, dq],
    queryFn: ({ pageParam }) => ipc.bookmarks(folderId, pageParam, sort, dq || null),
    initialPageParam: 1,
    getNextPageParam: (last) => (last.hasNext ? last.page + 1 : undefined),
    enabled: !!user && folderId > 0,
  });

  if (!user)
    return (
      <EmptyState icon={Bookmark} title="Войдите, чтобы видеть свои списки">
        <button className="btn primary" onClick={() => setDialogOpen(true)}>
          <LogIn size={16} /> Войти
        </button>
      </EmptyState>
    );

  const items = (list.data?.pages ?? []).flatMap((p) => p.items);
  return (
    <div>
      <div className="toolbar">
        <h1 className="h1" style={{ margin: 0 }}>
          Мои списки
        </h1>
        <span className="spacer" />
        <input className="input" placeholder="Поиск в списке" aria-label="Поиск в списке" value={q} onChange={(e) => setQ(e.target.value)} />
        <select className="select" aria-label="Сортировка" value={sort} onChange={(e) => setSort(e.target.value)}>
          {SORTS.map((s) => (
            <option key={s.value} value={s.value}>
              {s.label}
            </option>
          ))}
        </select>
      </div>
      <div className="tabs" role="tablist" style={{ marginBottom: 18 }}>
        {(folders.data ?? []).map((f) => (
          <button key={f.id} role="tab" className="tab" aria-selected={f.id === folderId} onClick={() => setParams({ folder: String(f.id) })}>
            <span className="dot" style={{ background: f.color ?? "var(--accent)" }} />
            {f.name}
            <span className="count">{f.count}</span>
          </button>
        ))}
      </div>
      {list.isPending && <CardSkeletons />}
      {list.isError && <EmptyState icon={Bookmark} title={list.error.message} />}
      {list.isSuccess && items.length === 0 && <EmptyState icon={Bookmark} title="В этом списке пока пусто" />}
      <div className="grid">
        {items.map((b, i) => (
          <div key={b.id} style={{ position: "relative" }}>
            <AnimeCard anime={b.media} index={i} meta={b.meta?.item_number ? `Просмотрено: ${b.meta.item_number} сер.` : undefined} />
            <CardActions bookmark={b} folders={folders.data ?? []} />
          </div>
        ))}
      </div>
      <Sentinel disabled={!list.hasNextPage || list.isFetchingNextPage} onVisible={() => void list.fetchNextPage()} />
    </div>
  );
}
