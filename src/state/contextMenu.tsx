/**
 * App-wide custom context menu.
 *
 * * Components attach item-specific menus with `onContextMenu={ctx.handler(() => items)}`.
 * * Text fields get Cut / Copy / Paste / Select all automatically.
 * * Selected text anywhere gets "Copy".
 * * Everywhere else the browser menu is suppressed (no "Inspect", "Reload" etc.).
 * @module state/contextMenu
 */
import { readText, writeText } from "@tauri-apps/plugin-clipboard-manager";
import {
  Bookmark, Camera, ClipboardPaste, Clock, Copy, Download, ExternalLink, FolderOpen, Link, Pause, Play, Scissors, SquareDashedMousePointer,
  Trash2, Type, User, type LucideIcon,
} from "lucide-react";
import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type MouseEvent as ReactMouseEvent, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";

/** Icon names usable in menu items. */
export type CtxIcon = "copy" | "cut" | "paste" | "select" | "open" | "play" | "pause" | "download" | "link" | "external" | "user" | "trash" | "bookmark" | "camera" | "folder" | "text" | "clock";

/** Icon lookup. */
const ICONS: Record<CtxIcon, LucideIcon> = {
  copy: Copy, cut: Scissors, paste: ClipboardPaste, select: SquareDashedMousePointer, open: ExternalLink, play: Play, pause: Pause,
  download: Download, link: Link, external: ExternalLink, user: User, trash: Trash2, bookmark: Bookmark, camera: Camera, folder: FolderOpen,
  text: Type, clock: Clock,
};

/** One menu action. */
export interface CtxItem {
  label: string;
  icon?: CtxIcon;
  /** Shortcut hint shown on the right. */
  hint?: string;
  danger?: boolean;
  disabled?: boolean;
  run: () => void | Promise<void>;
}

/** Menu entry: action or separator. */
export type CtxEntry = CtxItem | "sep";

/** Context API. */
export interface ContextMenuApi {
  /**
   * Builds an `onContextMenu` handler.
   * @param build Lazily builds the items.
   * @param title Optional header line.
   */
  handler: (build: () => CtxEntry[], title?: string) => (e: ReactMouseEvent) => void;
  /** Opens a menu at a point. */
  open: (x: number, y: number, items: CtxEntry[], title?: string) => void;
  /** Copies text to the clipboard. */
  copy: (text: string) => void;
}

/** Open menu state. */
interface MenuState {
  x: number;
  y: number;
  items: CtxEntry[];
  title?: string | undefined;
}

const Ctx = createContext<ContextMenuApi | null>(null);

/**
 * Writes text to the system clipboard (Tauri plugin, browser API fallback).
 * @param text Text.
 */
export async function copyText(text: string): Promise<void> {
  try {
    await writeText(text);
  } catch {
    await navigator.clipboard?.writeText(text).catch(() => undefined);
  }
}

/**
 * Reads text from the system clipboard.
 * @returns Clipboard text or empty string.
 */
export async function pasteText(): Promise<string> {
  try {
    return await readText();
  } catch {
    return (await navigator.clipboard?.readText().catch(() => "")) ?? "";
  }
}

/**
 * Whether an element is an editable text field.
 * @param el Element.
 */
export function isEditable(el: EventTarget | null): el is HTMLInputElement | HTMLTextAreaElement {
  if (el instanceof HTMLTextAreaElement) return !el.readOnly && !el.disabled;
  if (el instanceof HTMLInputElement) return ["text", "search", "url", "email", "number", "password", "tel", ""].includes(el.type) && !el.readOnly && !el.disabled;
  return false;
}

/**
 * Standard edit items for a text field.
 * @param field Field element.
 */
export function editItems(field: HTMLInputElement | HTMLTextAreaElement): CtxEntry[] {
  const hasSel = (field.selectionEnd ?? 0) > (field.selectionStart ?? 0);
  const selected = (): string => field.value.slice(field.selectionStart ?? 0, field.selectionEnd ?? 0);
  return [
    { label: "Вырезать", icon: "cut", hint: "Ctrl+X", disabled: !hasSel, run: async () => { await copyText(selected()); field.focus(); document.execCommand("delete"); } },
    { label: "Копировать", icon: "copy", hint: "Ctrl+C", disabled: !hasSel, run: () => copyText(selected()) },
    { label: "Вставить", icon: "paste", hint: "Ctrl+V", run: async () => { const t = await pasteText(); field.focus(); document.execCommand("insertText", false, t); } },
    "sep",
    { label: "Выделить всё", icon: "select", hint: "Ctrl+A", run: () => (field.focus(), field.select()) },
  ];
}

/**
 * Provider: renders the menu and installs the global fallback handler.
 * @param props.children App tree.
 */
export function ContextMenuProvider({ children }: { children: ReactNode }): ReactNode {
  const [menu, setMenu] = useState<MenuState | null>(null);
  const ref = useRef<HTMLDivElement | null>(null);
  const [pos, setPos] = useState<{ x: number; y: number } | null>(null);

  const open = useCallback((x: number, y: number, items: CtxEntry[], title?: string) => {
    if (!items.length) return;
    setPos(null);
    setMenu({ x, y, items, title });
  }, []);
  const close = useCallback(() => setMenu(null), []);
  const copy = useCallback((t: string) => void copyText(t), []);

  const handler = useCallback(
    (build: () => CtxEntry[], title?: string) => (e: ReactMouseEvent) => {
      e.preventDefault();
      e.stopPropagation();
      const sel = window.getSelection()?.toString().trim() ?? "";
      const items = build();
      const withSel: CtxEntry[] = sel ? [{ label: "Копировать выделенное", icon: "copy", hint: "Ctrl+C", run: () => copyText(sel) }, "sep", ...items] : items;
      open(e.clientX, e.clientY, withSel, title);
    },
    [open],
  );

  // Global fallback: text fields, selected text, otherwise suppress the browser menu.
  useEffect(() => {
    const onCtx = (e: MouseEvent): void => {
      if (e.defaultPrevented) return;
      e.preventDefault();

      if (isEditable(e.target)) return open(e.clientX, e.clientY, editItems(e.target));

      const items: CtxEntry[] = [];
      const sel = window.getSelection()?.toString().trim() ?? "";
      if (sel) {
        items.push({ label: "Копировать", icon: "copy", hint: "Ctrl+C", run: () => copyText(sel) }, "sep");
      }
      if (import.meta.env.DEV) {
        items.push({
          label: "Инструменты разработчика",
          icon: "open",
          hint: "F12",
          run: () => void invoke("open_devtools"),
        });
      }
      if (items.length) open(e.clientX, e.clientY, items);
    };
    document.addEventListener("contextmenu", onCtx);
    return () => document.removeEventListener("contextmenu", onCtx);
  }, [open]);

  // Close on outside click / Escape / scroll / resize.
  useEffect(() => {
    if (!menu) return;
    const onDown = (e: MouseEvent): void => {
      if (!ref.current?.contains(e.target as Node)) close();
    };
    const onKey = (e: KeyboardEvent): void => {
      if (e.key === "Escape") close();
    };
    document.addEventListener("mousedown", onDown);
    document.addEventListener("keydown", onKey);
    window.addEventListener("resize", close);
    document.addEventListener("scroll", close, true);
    return () => {
      document.removeEventListener("mousedown", onDown);
      document.removeEventListener("keydown", onKey);
      window.removeEventListener("resize", close);
      document.removeEventListener("scroll", close, true);
    };
  }, [menu, close]);

  // Keep the menu inside the window.
  useEffect(() => {
    if (!menu || !ref.current) return;
    const r = ref.current.getBoundingClientRect();
    setPos({ x: Math.min(menu.x, window.innerWidth - r.width - 8), y: Math.min(menu.y, window.innerHeight - r.height - 8) });
    ref.current.querySelector<HTMLButtonElement>(".ctx-item:not(:disabled)")?.focus({ preventScroll: true });
  }, [menu]);

  const api = useMemo(() => ({ handler, open, copy }), [handler, open, copy]);
  return (
    <Ctx.Provider value={api}>
      {children}
      {menu && (
        <div ref={ref} className="ctx-menu" role="menu" style={{ left: pos?.x ?? menu.x, top: pos?.y ?? menu.y, visibility: pos ? "visible" : "hidden" }}>
          {menu.title && <div className="ctx-label">{menu.title}</div>}
          {menu.items.map((it, i) => {
            if (it === "sep") return <div key={`s${i}`} className="ctx-sep" />;
            const Icon = it.icon ? ICONS[it.icon] : null;
            return (
              <button
                key={`${i}${it.label}`}
                role="menuitem"
                className={`ctx-item ${it.danger ? "danger" : ""}`}
                disabled={it.disabled}
                onClick={() => {
                  close();
                  void it.run();
                }}
              >
                {Icon ? <Icon size={14} /> : <span style={{ width: 14 }} />}
                {it.label}
                {it.hint && <span className="hint">{it.hint}</span>}
              </button>
            );
          })}
        </div>
      )}
    </Ctx.Provider>
  );
}

/** Fallback API when no provider is mounted (tests/isolated components). */
const NOOP: ContextMenuApi = { handler: () => () => undefined, open: () => undefined, copy: (t) => void copyText(t) };

/**
 * Context menu API.
 * @returns API (no-op outside the provider).
 */
export function useContextMenu(): ContextMenuApi {
  return useContext(Ctx) ?? NOOP;
}

/** Re-exported icon lookup for tests. */
export const CTX_ICONS = ICONS;
