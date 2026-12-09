/**
 * "Моменты": saved checkpoints of all titles with frame snapshots, grouped by title.
 * Click a moment to jump straight to it in the player.
 * @module pages/MomentsPage
 */
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Bookmark, Trash2 } from "lucide-react";
import { useMemo, useState, type ReactNode } from "react";
import { useNavigate } from "react-router-dom";
import { useUserImageBase } from "../components/ClipViews";
import { EmptyState, Skeleton } from "../components/ui";
import { formatTime } from "../lib/format";
import { ipc } from "../lib/ipc";
import type { Checkpoint } from "../lib/types";
import { useContextMenu } from "../state/contextMenu";

/**
 * Groups moments by title, keeping the newest title first.
 * @param list Moments (newest first).
 */
export function groupMoments(list: readonly Checkpoint[]): Array<{ animeId: number; title: string; items: Checkpoint[] }> {
  const out: Array<{ animeId: number; title: string; items: Checkpoint[] }> = [];
  for (const m of list) {
    const g = out.find((x) => x.animeId === m.animeId);
    if (g) g.items.push(m);
    else out.push({ animeId: m.animeId, title: m.title, items: [m] });
  }
  return out;
}

/**
 * Moments page.
 */
export default function MomentsPage(): ReactNode {
  const nav = useNavigate();
  const qc = useQueryClient();
  const ctx = useContextMenu();
  const base = useUserImageBase();
  const [q, setQ] = useState("");
  const moments = useQuery({ queryKey: ["checkpoints", "all"], queryFn: () => ipc.checkpointList(null) });
  const groups = useMemo(() => groupMoments((moments.data ?? []).filter((m) => `${m.title} ${m.note}`.toLowerCase().includes(q.toLowerCase()))), [moments.data, q]);

  /** Deletes a moment and refreshes lists. */
  const remove = async (id: string): Promise<void> => {
    await ipc.checkpointRemove(id);
    await qc.invalidateQueries({ queryKey: ["checkpoints"] });
  };

  return (
    <div className="stack" style={{ gap: 16 }}>
      <div className="toolbar" style={{ marginBottom: 0 }}>
        <span className="section-icon">
          <Bookmark size={17} />
        </span>
        <h1 className="h1" style={{ margin: 0 }}>
          Моменты
        </h1>
        <span className="dim">{moments.data?.length ?? 0}</span>
        <span className="spacer" />
        <input className="input" placeholder="Поиск по моментам" aria-label="Поиск по моментам" value={q} onChange={(e) => setQ(e.target.value)} />
      </div>
      {moments.isPending && (
        <div className="moment-grid">
          {Array.from({ length: 6 }, (_, i) => (
            <Skeleton key={i} ratio="16 / 9" radius={12} />
          ))}
        </div>
      )}
      {moments.isSuccess && groups.length === 0 && <EmptyState icon={Bookmark} title="Сохраняйте любимые моменты клавишей B в плеере" />}
      {groups.map((g) => (
        <section key={g.animeId} className="section" style={{ marginTop: 6 }}>
          <div className="section-head">
            <h2 className="h2">{g.title}</h2>
            <span className="dim">{g.items.length}</span>
          </div>
          <div className="moment-grid">
            {g.items.map((m, i) => {
              const go = (): void => void nav(`/watch/${m.slugUrl}/${m.episodeId}?t=${Math.floor(m.time)}`);
              return (
                <button
                  key={m.id}
                  className="moment-card"
                  style={{ animationDelay: `${Math.min(i, 16) * 35}ms` }}
                  onClick={go}
                  onContextMenu={ctx.handler(() => [
                    { label: "Перейти к моменту", icon: "play", run: go },
                    { label: "Копировать время", icon: "clock", run: () => ctx.copy(formatTime(m.time)) },
                    "sep",
                    { label: "Удалить момент", icon: "trash", danger: true, run: () => void remove(m.id) },
                  ], `${m.title} · серия ${m.episodeNumber}`)}
                >
                  <span className="moment-shot">
                    {base && <img src={`${base}moments/${m.id}`} alt="" loading="lazy" onError={(e) => (e.currentTarget.style.display = "none")} />}
                    <span className="moment-time">{formatTime(m.time)}</span>
                  </span>
                  <span className="row" style={{ gap: 6 }}>
                    <b style={{ flex: 1 }}>Серия {m.episodeNumber}</b>
                    <span className="dim">{new Date(m.createdAt).toLocaleDateString("ru-RU", { day: "numeric", month: "short" })}</span>
                    <span
                      className="nav-btn"
                      role="button"
                      aria-label="Удалить момент"
                      onClick={(e) => {
                        e.stopPropagation();
                        void remove(m.id);
                      }}
                    >
                      <Trash2 size={13} />
                    </span>
                  </span>
                </button>
              );
            })}
          </div>
        </section>
      ))}
    </div>
  );
}
