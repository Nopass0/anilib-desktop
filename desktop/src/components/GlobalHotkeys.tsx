/**
 * App-wide keyboard shortcuts (page switching, random title / theme, fullscreen), the shortcut
 * help dialog (F1 / Shift+?) and the floating "back to top" button.
 * @module components/GlobalHotkeys
 */
import { getCurrentWindow } from "@tauri-apps/api/window";
import { ArrowUp } from "lucide-react";
import { useCallback, useEffect, useState, type ReactNode } from "react";
import { useLocation, useNavigate } from "react-router-dom";
import { randomTitle } from "../lib/random";
import { randomThemeId, themeById } from "../lib/themes";
import { useSettings } from "../state/settings";
import { useToast } from "../state/toast";
import { Modal } from "./ui";

/** Pages reachable with Ctrl+1..9 (rail order). */
export const PAGE_KEYS: ReadonlyArray<[string, string]> = [
  ["/", "Новинки"],
  ["/catalog", "Каталог"],
  ["/lists", "Списки"],
  ["/stats", "Статистика"],
  ["/moments", "Моменты"],
  ["/clips", "Клипы"],
  ["/downloads", "Загрузки"],
];

/** Shortcuts shown in the help dialog. */
export const APP_SHORTCUTS: ReadonlyArray<[string, string]> = [
  ["Ctrl + K", "Поиск"],
  ...PAGE_KEYS.map(([, l], i): [string, string] => [`Ctrl + ${i + 1}`, l]),
  ["Ctrl + ,", "Настройки"],
  ["Ctrl + G", "Случайный тайтл"],
  ["Ctrl + Shift + T", "Случайная тема"],
  ["F11", "Полноэкранное окно"],
  ["Alt + ← / →", "Назад / вперёд"],
  ["Home", "Наверх страницы"],
  ["F1 / Shift + ?", "Эта справка"],
];

/**
 * Whether a keyboard event comes from a text field (shortcuts must not steal typing).
 * @param t Event target.
 */
export function isTyping(t: EventTarget | null): boolean {
  const el = t as HTMLElement | null;
  if (!el || typeof el.tagName !== "string") return false;
  return el.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(el.tagName);
}

/** Context needed to run a shortcut. */
export interface HotkeyActions {
  go: (path: string) => void;
  randomTitle: () => void;
  randomTheme: () => void;
  fullscreen: () => void;
  help: () => void;
  top: () => void;
}

/**
 * Maps a key event to an action.
 * @param e Key event.
 * @param a Actions.
 * @param watching Whether the player page is open (Home/F belong to the player there).
 * @returns `true` when handled.
 */
export function handleHotkey(e: Pick<KeyboardEvent, "key" | "code" | "ctrlKey" | "metaKey" | "shiftKey" | "altKey">, a: HotkeyActions, watching: boolean): boolean {
  const mod = e.ctrlKey || e.metaKey;
  if (mod && !e.altKey && !e.shiftKey && /^Digit[1-9]$/.test(e.code)) {
    const p = PAGE_KEYS[Number(e.code.slice(5)) - 1];
    if (!p) return false;
    a.go(p[0]);
    return true;
  }
  if (mod && !e.shiftKey && e.key === ",") return a.go("/settings"), true;
  if (mod && !e.shiftKey && e.code === "KeyG") return a.randomTitle(), true;
  if (mod && e.shiftKey && e.code === "KeyT") return a.randomTheme(), true;
  if (e.key === "F11") return a.fullscreen(), true;
  if (e.key === "F1" || (e.shiftKey && e.key === "?")) return a.help(), true;
  if (!watching && !mod && !e.altKey && e.key === "Home") return a.top(), true;
  return false;
}

/**
 * Global shortcuts + help dialog + back-to-top button.
 */
export function GlobalHotkeys(): ReactNode {
  const nav = useNavigate();
  const location = useLocation();
  const { settings, update } = useSettings();
  const toast = useToast();
  const [help, setHelp] = useState(false);
  const [showTop, setShowTop] = useState(false);
  const watching = location.pathname.startsWith("/watch");

  const top = useCallback(() => document.getElementById("page")?.scrollTo({ top: 0, behavior: "smooth" }), []);

  const lucky = useCallback(() => {
    toast.show("Ищу что-нибудь интересное…");
    randomTitle()
      .then((t) => {
        if (t) void nav(`/title/${t.slug_url}`);
        else toast.show("Каталог ничего не вернул", "error");
      })
      .catch(() => toast.show("Не удалось получить случайный тайтл", "error"));
  }, [nav, toast]);

  useEffect(() => {
    const actions: HotkeyActions = {
      go: (p) => void nav(p),
      randomTitle: lucky,
      randomTheme: () => {
        const id = randomThemeId(settings.theme);
        void update({ theme: id });
        toast.show(`Тема: ${themeById(id).name}`);
      },
      fullscreen: () => {
        try {
          const w = getCurrentWindow();
          void w.isFullscreen().then((f) => w.setFullscreen(!f)).catch(() => undefined);
        } catch {
          /* not in Tauri */
        }
      },
      help: () => setHelp((h) => !h),
      top,
    };
    const onKey = (e: KeyboardEvent): void => {
      if (e.defaultPrevented || isTyping(e.target)) return;
      if (handleHotkey(e, actions, watching)) e.preventDefault();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [nav, lucky, settings.theme, update, toast, top, watching]);

  // "Back to top" appears after scrolling down a screen.
  useEffect(() => {
    const page = document.getElementById("page");
    if (!page) return;
    const onScroll = (): void => setShowTop(page.scrollTop > page.clientHeight * 1.2);
    onScroll();
    page.addEventListener("scroll", onScroll, { passive: true });
    return () => page.removeEventListener("scroll", onScroll);
  }, [location.pathname]);

  return (
    <>
      {showTop && !watching ? (
        <button className="to-top glass-strong" aria-label="Наверх" title="Наверх (Home)" onClick={top}>
          <ArrowUp size={18} />
        </button>
      ) : null}
      <Modal open={help} onClose={() => setHelp(false)} title="Горячие клавиши">
        <div className="hotkey-grid">
          {APP_SHORTCUTS.map(([k, d]) => (
            <div key={k} className="row" style={{ justifyContent: "space-between", gap: 16 }}>
              <span className="muted">{d}</span>
              <span className="kbd">{k}</span>
            </div>
          ))}
        </div>
        <p className="dim" style={{ fontSize: 12, marginTop: 14 }}>
          Клавиши плеера — в Настройках → Клавиши.
        </p>
      </Modal>
    </>
  );
}
