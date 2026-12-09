/**
 * Custom glass title bar: brand, back/forward, search, theme switch, account, and window controls.
 * Empty areas carry `data-tauri-drag-region`, so the window can be dragged and double-click
 * maximises it, like a native title bar.
 * @module components/TitleBar
 */
import { ArrowLeft, ArrowRight, Copy, Dices, Keyboard, LogIn, Minus, Square, X } from "lucide-react";
import { randomTitle } from "../lib/random";
import { useToast } from "../state/toast";
import { useEffect, useMemo, useState, type ReactNode } from "react";
import { useLocation, useNavigate } from "react-router-dom";
import { windowControls, type WindowControls } from "../lib/window";
import { useAuth } from "../state/auth";
import { SearchBox } from "./SearchBox";
import { Logo } from "./Logo";
import { ThemePicker } from "./ThemePicker";

/** Props. */
export interface TitleBarProps {
  /** Injected window controls (tests). */
  controls?: WindowControls;
}

/**
 * Title bar component.
 * @param props Component props.
 */
export function TitleBar({ controls }: TitleBarProps): ReactNode {
  const win = useMemo(() => controls ?? windowControls(), [controls]);
  const [maximized, setMaximized] = useState(false);
  const nav = useNavigate();
  const location = useLocation();
  // React Router stores the history index in `history.state.idx`; 0 means there is nowhere to go back.
  const canBack = ((window.history.state as { idx?: number } | null)?.idx ?? 0) > 0 || location.key !== "default";
  const { user, setDialogOpen } = useAuth();
  const toast = useToast();
  const [rolling, setRolling] = useState(false);
  /** Opens a random well-rated title. */
  const lucky = (): void => {
    if (rolling) return;
    setRolling(true);
    randomTitle()
      .then((t) => (t ? void nav(`/title/${t.slug_url}`) : toast.show("Каталог ничего не вернул", "error")))
      .catch(() => toast.show("Не удалось получить случайный тайтл", "error"))
      .finally(() => setRolling(false));
  };

  useEffect(() => {
    let off: (() => void) | undefined;
    const refresh = (): void => void win.isMaximized().then(setMaximized).catch(() => undefined);
    refresh();
    void win.onResized(refresh).then((f) => (off = f));
    return () => off?.();
  }, [win]);

  return (
    <header className="titlebar" data-tauri-drag-region>
      <div className="tb-left" data-tauri-drag-region>
        <div className="brand" data-tauri-drag-region>
          <Logo size={20} />
          <span className="wordmark">Ani<em>Lib</em></span>
        </div>
        <button className="nav-btn" aria-label="Назад" title="Назад (Alt+←)" disabled={!canBack} onClick={() => nav(-1)}>
          <ArrowLeft size={15} strokeWidth={2} />
        </button>
        <button className="nav-btn" aria-label="Вперёд" title="Вперёд (Alt+→)" onClick={() => nav(1)}>
          <ArrowRight size={15} strokeWidth={2} />
        </button>
      </div>

      <SearchBox />

      <div className="tb-right" data-tauri-drag-region>
        <button className="btn ghost sm" aria-label="Случайный тайтл" title="Мне повезёт — случайный тайтл (Ctrl+G)" onClick={lucky} disabled={rolling}>
          <Dices size={16} className={rolling ? "spin-soft" : undefined} />
        </button>
        <button className="btn ghost sm" aria-label="Горячие клавиши" title="Горячие клавиши (F1)" onClick={() => window.dispatchEvent(new KeyboardEvent("keydown", { key: "F1" }))}>
          <Keyboard size={16} />
        </button>
        <ThemePicker />
        {user ? (
          <button className="btn ghost sm" onClick={() => nav("/lists")} title="Мои списки">
            <span className="avatar avatar-initial" aria-hidden>
              {(user.username.trim().charAt(0) || "А").toUpperCase()}
            </span>
            <span style={{ maxWidth: 120, overflow: "hidden", textOverflow: "ellipsis" }}>{user.username}</span>
          </button>
        ) : (
          <button className="btn sm" onClick={() => setDialogOpen(true)}>
            <LogIn size={15} /> Войти
          </button>
        )}
        <div className="win-controls">
          <button className="win-btn" aria-label="Свернуть" onClick={() => void win.minimize()}>
            <Minus size={16} />
          </button>
          <button className="win-btn" aria-label={maximized ? "Восстановить" : "Развернуть"} onClick={() => void win.toggleMaximize().then(() => win.isMaximized().then(setMaximized))}>
            {maximized ? <Copy size={13} style={{ transform: "scaleX(-1)" }} /> : <Square size={12} />}
          </button>
          <button className="win-btn close" aria-label="Закрыть" onClick={() => void win.close()}>
            <X size={17} />
          </button>
        </div>
      </div>
    </header>
  );
}
