/**
 * Settings block of the built-in offline translator: engine choice, model status, one-click
 * download with live progress.
 * @module components/MtCard
 */
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { CheckCircle2, Download, Languages } from "lucide-react";
import { useEffect, useState, type ReactNode } from "react";
import { onBackend } from "../lib/events";
import { formatBytes } from "../lib/format";
import { ipc, toAppError } from "../lib/ipc";
import type { ModelProgress, TranslatorConfig } from "../lib/types";
import { useToast } from "../state/toast";
import { Segmented } from "./ui";

/** Display names of the models. */
const NAMES: Record<string, string> = { "ja-en": "Японский → английский", "en-ru": "Английский → русский" };

/** Props. */
export interface MtCardProps {
  translator: TranslatorConfig;
  onEngine: (engine: TranslatorConfig["engine"]) => void;
}

/**
 * Built-in translator card.
 * @param props Component props.
 */
export function MtCard({ translator, onEngine }: MtCardProps): ReactNode {
  const qc = useQueryClient();
  const toast = useToast();
  const status = useQuery({ queryKey: ["mt-status"], queryFn: ipc.mtStatus });
  const [progress, setProgress] = useState<ModelProgress | null>(null);

  useEffect(() => {
    const a = onBackend("models://progress", (p) => {
      if (p.id !== "ja-en" && p.id !== "en-ru") return;
      setProgress(p);
      if (p.done) {
        setProgress(null);
        void qc.invalidateQueries({ queryKey: ["mt-status"] });
        toast.show("Модели перевода установлены — перевод работает офлайн", "success");
      }
    }).catch(() => () => undefined);
    const b = onBackend("models://error", (e) => {
      setProgress(null);
      void qc.invalidateQueries({ queryKey: ["mt-status"] });
      toast.show(`Загрузка моделей прервалась: ${e.message}. Нажмите ещё раз — докачается.`, "error");
    }).catch(() => () => undefined);
    return () => {
      void a.then((f) => f());
      void b.then((f) => f());
    };
  }, [qc, toast]);

  /** Starts the download. */
  const download = async (): Promise<void> => {
    try {
      await ipc.mtDownload();
      setProgress({ id: "ja-en", file: "", received: 0, total: 0, overall: 0, done: false });
    } catch (e) {
      toast.show(toAppError(e).message, "error");
    }
  };

  const busy = progress !== null || status.data?.downloading === true;
  return (
    <div className="stack" style={{ gap: 12 }}>
      <div className="row">
        <Segmented<TranslatorConfig["engine"]>
          label="Движок перевода"
          value={translator.engine}
          onChange={onEngine}
          options={[
            { value: "builtin", label: "Встроенный (офлайн)" },
            { value: "external", label: "Внешний сервер" },
          ]}
        />
      </div>
      {translator.engine === "builtin" && (
        <>
          <div className="setting-desc">
            Нейросети OPUS-MT работают прямо внутри приложения на Rust: без интернета и без сторонних программ. Японский переводится через английский. Нужно один раз скачать модели (~600 МБ).
          </div>
          {(status.data?.models ?? [])
            .filter((m) => m.id === "ja-en" || m.id === "en-ru")
            .map((m) => (
              <div key={m.id} className="row" style={{ gap: 8 }}>
                {m.installed ? <CheckCircle2 size={15} color="var(--success)" /> : <Languages size={15} className="dim" />}
                <span style={{ flex: 1 }}>{NAMES[m.id] ?? m.id}</span>
                <span className="dim">{m.installed ? formatBytes(m.bytes) : "не скачана"}</span>
              </div>
            ))}
          {busy ? (
            <div className="stack" style={{ gap: 6 }}>
              <div className="progress">
                <i style={{ width: `${Math.round((progress?.overall ?? 0) * 100)}%` }} />
              </div>
              <div className="dim" style={{ fontSize: 12 }}>
                {progress?.file ? `${NAMES[progress.id] ?? progress.id}: ${progress.file} · ${formatBytes(progress.received)}${progress.total ? ` из ${formatBytes(progress.total)}` : ""}` : "Подготовка…"}
              </div>
            </div>
          ) : !status.data?.ready ? (
            <button className="btn primary" style={{ justifySelf: "start" }} onClick={() => void download()}>
              <Download size={14} /> Скачать модели перевода
            </button>
          ) : (
            <div className="row" style={{ color: "var(--success)", fontSize: 12.5 }}>
              <CheckCircle2 size={14} /> Встроенный переводчик готов
            </div>
          )}
        </>
      )}
    </div>
  );
}
