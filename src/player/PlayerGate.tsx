/**
 * Shown in place of the video when no direct (own-CDN) source is available: explains why, offers
 * login (which unlocks the AniLib player with 1080p, downloads, prefetch and OCR) and lets the user
 * explicitly fall back to the external iframe player.
 * @module player/PlayerGate
 */
import { ExternalLink, KeyRound, LogIn } from "lucide-react";
import type { ReactNode } from "react";
import { Img } from "../components/Img";
import { Logo } from "../components/Logo";

/** Why the gate is shown. */
export type GateReason = "login" | "no-direct";

/** Props. */
export interface PlayerGateProps {
  reason: GateReason;
  /** Background picture (cover). */
  cover: string | null;
  /** Open the login dialog. */
  onLogin: () => void;
  /** Use the external player (null when there is none). */
  onExternal: (() => void) | null;
}

/** Features unlocked by the own player. */
const FEATURES = ["До 1080p", "Мгновенная перемотка", "Предзагрузка серий", "Скачивание", "OCR-перевод надписей"] as const;

/**
 * Gate component.
 * @param props Component props.
 */
export function PlayerGate({ reason, cover, onLogin, onExternal }: PlayerGateProps): ReactNode {
  return (
    <div className="player gate">
      <Img src={cover} className="gate-bg" />
      <div className="gate-card glass-strong">
        <Logo size={40} />
        <div className="gate-title">{reason === "login" ? "Войдите, чтобы включить плеер AniLib" : "У этой серии нет потока AniLib"}</div>
        <div className="gate-text">
          {reason === "login"
            ? "Без входа сайт отдаёт только внешний плеер. После входа откроется собственный плеер приложения:"
            : "Доступен только внешний плеер выбранной озвучки. Выберите другую озвучку с пометкой AniLib или откройте внешний плеер."}
        </div>
        {reason === "login" && (
          <div className="chips" style={{ justifyContent: "center" }}>
            {FEATURES.map((f) => (
              <span key={f} className="chip on">
                {f}
              </span>
            ))}
          </div>
        )}
        <div className="row" style={{ justifyContent: "center", marginTop: 4 }}>
          {reason === "login" && (
            <button className="btn primary" onClick={onLogin}>
              <LogIn size={15} /> Войти
            </button>
          )}
          {reason === "login" && (
            <button className="btn" onClick={onLogin} title="Вход по токену или файлу auth.json">
              <KeyRound size={15} /> Токен / auth.json
            </button>
          )}
          {onExternal && (
            <button className="btn ghost" onClick={onExternal}>
              <ExternalLink size={15} /> Внешний плеер
            </button>
          )}
        </div>
      </div>
    </div>
  );
}
