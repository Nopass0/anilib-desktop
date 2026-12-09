/**
 * Opening marker controls for the watch page: mark the opening start and end once per title, then the
 * player skips it automatically in every episode by comparing frame fingerprints.
 * @module player/OpeningMarker
 */
import { FastForward, Flag, FlagOff, Loader2, X } from "lucide-react";
import { useState, type ReactNode } from "react";
import { formatTime } from "../lib/format";
import { ipc, toAppError } from "../lib/ipc";
import { captureOpening, type OpeningMark } from "../lib/opening";

/** Props. */
export interface OpeningMarkerProps {
  animeId: number;
  episodeId: number;
  video: HTMLVideoElement | null;
  /** Stream URL used to capture reference frames. */
  streamUrl: string | null;
  /** Current mark of the title. */
  mark: OpeningMark | null;
  /** Auto-skip setting. */
  autoSkip: boolean;
  onAutoSkip: (on: boolean) => void;
  /** Called after the mark was saved or removed. */
  onChanged: () => void;
  notify: (text: string, kind?: "error" | "info") => void;
}

/**
 * Marker component.
 * @param props Component props.
 */
export function OpeningMarker({ animeId, episodeId, video, streamUrl, mark, autoSkip, onAutoSkip, onChanged, notify }: OpeningMarkerProps): ReactNode {
  const [start, setStart] = useState<number | null>(null);
  const [busy, setBusy] = useState(false);

  /** Captures fingerprints between the marked start and the current time and saves them. */
  const finish = async (): Promise<void> => {
    if (start === null || !video || !streamUrl) return;
    const length = video.currentTime - start;
    if (length < 5 || length > 300) {
      notify("Конец опенинга должен быть через 5 секунд – 5 минут после начала", "error");
      return;
    }
    setBusy(true);
    try {
      const frames = await captureOpening(streamUrl, start, length);
      if (!frames.length) throw new Error("В начале опенинга только однотонные кадры — отметьте начало чуть позже");
      await ipc.openingSet(animeId, { length, start, frames, episodeId });
      setStart(null);
      if (!autoSkip) onAutoSkip(true);
      onChanged();
      notify(`Опенинг отмечен (${formatTime(length)}, ${frames.length} опорных кадров). Он будет пропускаться во всех сериях.`, "info");
    } catch (e) {
      notify(toAppError(e).message, "error");
    } finally {
      setBusy(false);
    }
  };

  if (start !== null) {
    return (
      <div className="op-marker">
        <span className="dim">Опенинг с {formatTime(start)}</span>
        <button className="btn sm primary" disabled={busy} onClick={() => void finish()} title="Перемотайте на последний кадр опенинга и нажмите">
          {busy ? <Loader2 size={14} className="spin" /> : <FlagOff size={14} />} Конец здесь
        </button>
        <button className="nav-btn" aria-label="Отмена" onClick={() => setStart(null)}>
          <X size={14} />
        </button>
      </div>
    );
  }
  if (mark) {
    return (
      <div className="op-marker">
        <button className={`btn sm ${autoSkip ? "on" : ""}`} onClick={() => onAutoSkip(!autoSkip)} title={`Опенинг ${formatTime(mark.length)} — пропуск по кадрам`}>
          <FastForward size={14} /> Автопропуск опенинга{autoSkip ? " · вкл" : " · выкл"}
        </button>
        <button
          className="nav-btn"
          aria-label="Удалить отметку опенинга"
          title="Удалить отметку опенинга"
          onClick={() =>
            void ipc
              .openingRemove(animeId)
              .then(onChanged)
              .catch((e: unknown) => notify(toAppError(e).message, "error"))
          }
        >
          <X size={14} />
        </button>
      </div>
    );
  }
  return (
    <button className="btn sm" disabled={!video || !streamUrl} onClick={() => video && setStart(video.currentTime)} title="Встаньте на первый кадр опенинга и нажмите">
      <Flag size={14} /> Начало опенинга
    </button>
  );
}
