/**
 * Clip UI building blocks: card grid and the vertical clip viewer modal.
 * @module components/ClipViews
 */
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { Film, FolderOpen, Play, Trash2, Tv } from "lucide-react";
import { useState, type ReactNode } from "react";
import { useNavigate } from "react-router-dom";
import { formatBytes, formatTime } from "../lib/format";
import { ipc, toAppError } from "../lib/ipc";
import { qualityLabel } from "../lib/player";
import type { ClipRecord } from "../lib/types";
import { useContextMenu } from "../state/contextMenu";
import { useToast } from "../state/toast";
import { EmptyState, Modal } from "./ui";

/**
 * URL prefix of user images, cached for the session.
 * @returns Prefix or `null` while loading.
 */
export function useUserImageBase(): string | null {
  return useQuery({ queryKey: ["user-image-base"], queryFn: ipc.userImageBase, staleTime: Infinity }).data ?? null;
}

/**
 * Vertical player for a saved clip.
 * @param props.clip Clip (or `null` = closed).
 * @param props.onClose Close callback.
 */
export function ClipViewer({ clip, onClose }: { clip: ClipRecord | null; onClose: () => void }): ReactNode {
  const nav = useNavigate();
  const qc = useQueryClient();
  const toast = useToast();
  const url = useQuery({ queryKey: ["clip-url", clip?.id], queryFn: () => ipc.clipUrl(clip?.id ?? ""), enabled: !!clip });
  if (!clip) return null;
  return (
    <Modal open wide onClose={onClose} title={clip.caption || clip.title}>
      <div className="clip-viewer">
        {url.data ? <video src={url.data} controls autoPlay loop playsInline /> : <div className="clip-preview" />}
        <div className="stack" style={{ gap: 10 }}>
          <div>
            <b>{clip.title}</b>
            <div className="dim">
              Серия {clip.episodeNumber} · {formatTime(clip.start)}–{formatTime(clip.end)} · {clip.team}
            </div>
            <div className="dim">
              {clip.width}×{clip.height} · {clip.ext.toUpperCase()} · {formatBytes(clip.size)} · из {qualityLabel(clip.quality)}
            </div>
          </div>
          <button className="btn" onClick={() => (onClose(), nav(`/watch/${clip.slugUrl}/${clip.episodeId}?t=${Math.floor(clip.start)}`))}>
            <Tv size={14} /> Открыть серию на этом месте
          </button>
          <button className="btn" onClick={() => void revealItemInDir(clip.path).catch((e: unknown) => toast.show(toAppError(e).message, "error"))}>
            <FolderOpen size={14} /> Показать файл
          </button>
          <button
            className="btn danger"
            onClick={() =>
              void ipc
                .clipRemove(clip.id, true)
                .then(() => qc.invalidateQueries({ queryKey: ["clips"] }))
                .then(() => (onClose(), toast.show("Клип удалён", "success")))
            }
          >
            <Trash2 size={14} /> Удалить клип
          </button>
        </div>
      </div>
    </Modal>
  );
}

/**
 * Grid of clip cards with a viewer.
 * @param props.clips Clips.
 * @param props.showTitle Show the title name under each card.
 * @param props.empty Empty-state text.
 */
export function ClipGrid({ clips, showTitle = true, empty = "Клипов пока нет — нажмите ножницы (X) в плеере" }: { clips: readonly ClipRecord[]; showTitle?: boolean; empty?: string }): ReactNode {
  const base = useUserImageBase();
  const [open, setOpen] = useState<ClipRecord | null>(null);
  const ctx = useContextMenu();
  const qc = useQueryClient();
  if (!clips.length) return <EmptyState icon={Film} title={empty} />;
  return (
    <>
      <div className="clip-grid">
        {clips.map((c, i) => (
          <button
            key={c.id}
            className="clip-card"
            style={{ animationDelay: `${Math.min(i, 20) * 30}ms` }}
            onClick={() => setOpen(c)}
            onContextMenu={ctx.handler(() => [
              { label: "Смотреть клип", icon: "play", run: () => setOpen(c) },
              { label: "Показать файл", icon: "folder", run: () => void revealItemInDir(c.path) },
              "sep",
              { label: "Удалить клип", icon: "trash", danger: true, run: () => void ipc.clipRemove(c.id, true).then(() => qc.invalidateQueries({ queryKey: ["clips"] })) },
            ], c.title)}
          >
            <span className="clip-thumb">
              {base && <img src={`${base}clips/${c.id}`} alt="" loading="lazy" onError={(e) => (e.currentTarget.style.display = "none")} />}
              <span className="clip-play">
                <Play size={34} fill="#fff" />
              </span>
              <span className="clip-dur">{formatTime(c.end - c.start)}</span>
            </span>
            <span className="clip-meta">
              <b>{c.caption || (showTitle ? c.title : `Серия ${c.episodeNumber}`)}</b>
              <span className="dim">
                {showTitle ? `${c.title} · ` : ""}Серия {c.episodeNumber} · {formatTime(c.start)}
              </span>
              <span className="dim">{c.team}</span>
            </span>
          </button>
        ))}
      </div>
      <ClipViewer clip={open} onClose={() => setOpen(null)} />
    </>
  );
}
