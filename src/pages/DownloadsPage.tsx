/**
 * Downloads: queue with live progress, offline playback, open folder, cancel/remove; cache usage.
 * @module pages/DownloadsPage
 */
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { revealItemInDir, openPath } from "@tauri-apps/plugin-opener";
import { Download, FolderOpen, HardDrive, Play, RotateCw, Trash2, X } from "lucide-react";
import type { ReactNode } from "react";
import { useNavigate } from "react-router-dom";
import { EmptyState } from "../components/ui";
import { formatBytes } from "../lib/format";
import { ipc, toAppError } from "../lib/ipc";
import type { DownloadRecord, DownloadStatus } from "../lib/types";
import { useDownloads } from "../state/downloads";
import { useToast } from "../state/toast";
import { Img } from "../components/Img";

/** Status labels. */
const STATUS: Record<DownloadStatus, string> = {
  queued: "В очереди",
  downloading: "Загрузка",
  done: "Готово",
  error: "Ошибка",
  cancelled: "Отменено",
};

/**
 * One download row.
 * @param props.r Record.
 */
function Row({ r }: { r: DownloadRecord }): ReactNode {
  const nav = useNavigate();
  const toast = useToast();
  const frac = r.total ? r.received / r.total : r.status === "done" ? 1 : 0;
  /** Runs an action, reporting errors. */
  const act = (fn: () => Promise<unknown>): void => void fn().catch((e: unknown) => toast.show(toAppError(e).message, "error"));
  return (
    <div className="glass panel row" style={{ gap: 14, padding: 12 }}>
      <Img src={r.cover} className="dl-cover" priority="low" />
      <div style={{ flex: 1, minWidth: 0 }}>
        <div style={{ fontWeight: 600 }}>
          {r.title} · {r.episodeNumber} серия
        </div>
        <div className="dim" style={{ fontSize: 12 }}>
          {r.team} · {r.quality}p · {STATUS[r.status]}
          {r.total ? ` · ${formatBytes(r.received)} / ${formatBytes(r.total)}` : ""}
          {r.error && r.status === "error" ? ` · ${r.error}` : ""}
        </div>
        {r.status !== "done" && (
          <div className="progress" style={{ marginTop: 8 }}>
            <i style={{ width: `${Math.round(frac * 100)}%` }} />
          </div>
        )}
      </div>
      {r.status === "done" && (
        <button className="btn sm" onClick={() => nav(`/watch/${r.slugUrl}/${r.episodeId}`)}>
          <Play size={14} /> Смотреть
        </button>
      )}
      {r.status === "done" && r.filePath && (
        <button className="btn ghost icon-btn" aria-label="Показать в папке" title="Показать в папке" onClick={() => act(() => revealItemInDir(r.filePath ?? ""))}>
          <FolderOpen size={16} />
        </button>
      )}
      {(r.status === "error" || r.status === "cancelled") && (
        <button className="btn ghost icon-btn" aria-label="Повторить" title="Повторить" onClick={() => act(() => ipc.downloadStart(r))}>
          <RotateCw size={16} />
        </button>
      )}
      {(r.status === "downloading" || r.status === "queued") && (
        <button className="btn ghost icon-btn" aria-label="Отменить" title="Отменить" onClick={() => act(() => ipc.downloadCancel(r.id))}>
          <X size={16} />
        </button>
      )}
      <button className="btn ghost icon-btn danger" aria-label="Удалить" title="Удалить (с файлом)" onClick={() => act(() => ipc.downloadRemove(r.id, true))}>
        <Trash2 size={16} />
      </button>
    </div>
  );
}

/**
 * Downloads page.
 */
export default function DownloadsPage(): ReactNode {
  const list = useDownloads();
  const qc = useQueryClient();
  const toast = useToast();
  const usage = useQuery({ queryKey: ["cache-usage"], queryFn: ipc.cacheUsage, refetchInterval: 5000 });
  const dir = useQuery({ queryKey: ["downloads-dir"], queryFn: ipc.downloadsDir });

  /** Clears the streaming cache. */
  const clear = async (): Promise<void> => {
    try {
      const freed = await ipc.cacheClear();
      toast.show(`Освобождено ${formatBytes(freed)}`, "success");
      await qc.invalidateQueries({ queryKey: ["cache-usage"] });
    } catch (e) {
      toast.show(toAppError(e).message, "error");
    }
  };

  return (
    <div className="stack" style={{ gap: 16 }}>
      <div className="toolbar" style={{ marginBottom: 0 }}>
        <h1 className="h1" style={{ margin: 0 }}>
          Загрузки
        </h1>
        <span className="spacer" />
        {dir.data && (
          <button className="btn sm" onClick={() => void openPath(dir.data).catch((e: unknown) => toast.show(toAppError(e).message, "error"))}>
            <FolderOpen size={14} /> Открыть папку
          </button>
        )}
      </div>
      <div className="glass panel row">
        <HardDrive size={20} className="muted" />
        <div style={{ flex: 1 }}>
          <div style={{ fontWeight: 600 }}>Кэш видео</div>
          <div className="dim" style={{ fontSize: 12 }}>
            {usage.data ? `${formatBytes(usage.data.bytes)} из ${formatBytes(usage.data.limit)} · ${usage.data.files} файлов. Уже просмотренное и предзагруженное воспроизводится без сети.` : "…"}
          </div>
          {usage.data && (
            <div className="progress" style={{ marginTop: 8 }}>
              <i style={{ width: `${Math.min(100, (usage.data.bytes / usage.data.limit) * 100)}%` }} />
            </div>
          )}
        </div>
        <button className="btn sm" onClick={() => void clear()}>
          <Trash2 size={14} /> Очистить
        </button>
      </div>
      {list.length === 0 ? (
        <EmptyState icon={Download} title="Загрузок пока нет">
          <div className="dim">Скачивайте серии со страницы тайтла или прямо из плеера.</div>
        </EmptyState>
      ) : (
        list.map((r) => <Row key={r.id} r={r} />)
      )}
    </div>
  );
}
