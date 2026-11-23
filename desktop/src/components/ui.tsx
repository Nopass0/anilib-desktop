/**
 * Small reusable UI primitives: Switch, Segmented, Menu, Modal, Skeleton, EmptyState, Sentinel.
 * @module components/ui
 */
import { useEffect, useRef, useState, type ReactNode } from "react";
import type { LucideIcon } from "lucide-react";

/**
 * Accessible on/off switch.
 * @param props.checked State.
 * @param props.onChange Called with the new state.
 * @param props.label Accessible name.
 */
export function Switch({ checked, onChange, label }: { checked: boolean; onChange: (v: boolean) => void; label: string }): ReactNode {
  return <button type="button" role="switch" aria-checked={checked} aria-label={label} className="switch" onClick={() => onChange(!checked)} />;
}

/** Option of {@link Segmented}. */
export interface SegmentOption<T extends string | number> {
  value: T;
  label: ReactNode;
}

/**
 * Segmented control (single choice).
 * @param props.value Selected value.
 * @param props.options Options.
 * @param props.onChange Selection callback.
 * @param props.label Accessible group name.
 */
export function Segmented<T extends string | number>({ value, options, onChange, label }: { value: T; options: ReadonlyArray<SegmentOption<T>>; onChange: (v: T) => void; label: string }): ReactNode {
  return (
    <div className="segmented" role="group" aria-label={label}>
      {options.map((o) => (
        <button key={String(o.value)} type="button" aria-pressed={o.value === value} onClick={() => onChange(o.value)}>
          {o.label}
        </button>
      ))}
    </div>
  );
}

/**
 * Closes something when clicking outside `ref` or pressing Escape.
 * @param open Whether active.
 * @param onClose Close callback.
 * @returns Ref to attach to the container.
 */
export function useDismiss<T extends HTMLElement>(open: boolean, onClose: () => void): React.RefObject<T | null> {
  const ref = useRef<T | null>(null);
  useEffect(() => {
    if (!open) return;
    const onDown = (e: MouseEvent): void => {
      if (ref.current && !ref.current.contains(e.target as Node)) onClose();
    };
    const onKey = (e: KeyboardEvent): void => {
      if (e.key === "Escape") onClose();
    };
    document.addEventListener("mousedown", onDown);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onDown);
      document.removeEventListener("keydown", onKey);
    };
  }, [open, onClose]);
  return ref;
}

/**
 * Dropdown menu anchored to a trigger.
 * @param props.trigger Renders the trigger given `toggle`.
 * @param props.children Menu content given `close`.
 * @param props.placement Vertical placement.
 * @param props.align Horizontal alignment.
 */
export function Menu({
  trigger,
  children,
  placement = "down",
  align = "left",
}: {
  trigger: (toggle: () => void, open: boolean) => ReactNode;
  children: (close: () => void) => ReactNode;
  placement?: "up" | "down";
  align?: "left" | "right";
}): ReactNode {
  const [open, setOpen] = useState(false);
  const close = (): void => setOpen(false);
  const ref = useDismiss<HTMLDivElement>(open, close);
  return (
    <div className="menu-wrap" ref={ref}>
      {trigger(() => setOpen((o) => !o), open)}
      {open && (
        <div className={`menu glass-strong ${placement} ${align === "right" ? "right" : ""}`} role="menu">
          {children(close)}
        </div>
      )}
    </div>
  );
}

/**
 * Menu item.
 * @param props.onClick Action.
 * @param props.checked Radio-like checked state.
 * @param props.icon Optional icon.
 * @param props.children Label.
 */
export function MenuItem({ onClick, checked, icon: Icon, children }: { onClick: () => void; checked?: boolean; icon?: LucideIcon; children: ReactNode }): ReactNode {
  return (
    <button type="button" role={checked === undefined ? "menuitem" : "menuitemradio"} aria-checked={checked} className="menu-item" onClick={onClick}>
      {Icon ? <Icon size={15} /> : null}
      <span style={{ flex: 1 }}>{children}</span>
      {checked ? <span aria-hidden>●</span> : null}
    </button>
  );
}

/**
 * Modal dialog with backdrop; Escape/backdrop click closes.
 * @param props.open Visibility.
 * @param props.onClose Close callback.
 * @param props.title Heading.
 * @param props.children Content.
 */
export function Modal({ open, onClose, title, children, wide = false }: { open: boolean; onClose: () => void; title: string; children: ReactNode; wide?: boolean }): ReactNode {
  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent): void => {
      if (e.key === "Escape") onClose();
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [open, onClose]);
  if (!open) return null;
  return (
    <div className="modal-backdrop" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div className={`modal glass-strong ${wide ? "wide" : ""}`} role="dialog" aria-modal="true" aria-label={title}>
        <h2 className="h2" style={{ marginBottom: 14 }}>
          {title}
        </h2>
        {children}
      </div>
    </div>
  );
}

/**
 * Glass placeholder with an animated gradient shimmer.
 * @param props.w Width (CSS).
 * @param props.h Height (CSS).
 * @param props.ratio Aspect ratio instead of height.
 * @param props.radius Border radius (CSS).
 * @param props.line Text-line style (thin, no border).
 */
export function Skeleton({ w = "100%", h, ratio, radius, line }: { w?: string | number; h?: string | number; ratio?: string; radius?: string | number; line?: boolean }): ReactNode {
  return <div className={`skeleton ${line ? "line" : ""}`} style={{ width: w, height: h, aspectRatio: ratio, borderRadius: radius }} aria-hidden />;
}

/**
 * Grid of poster-card skeletons (cover + two text lines), with staggered appearance.
 * @param props.count Number of cards.
 */
export function CardSkeletons({ count = 12 }: { count?: number }): ReactNode {
  return (
    <div className="grid" aria-busy="true" aria-label="Загрузка">
      {Array.from({ length: count }, (_, i) => (
        <div key={i} className="stack" style={{ gap: 9, animation: `rise-in 520ms var(--ease) ${i * 30}ms both` }}>
          <Skeleton ratio="2 / 3" radius="var(--r-lg)" />
          <Skeleton h={12} w="85%" line />
          <Skeleton h={10} w="45%" line />
        </div>
      ))}
    </div>
  );
}

/**
 * Skeletons shaped like feed entries (cover + text + episode pills).
 * @param props.count Number of entries.
 */
export function FeedSkeletons({ count = 8 }: { count?: number }): ReactNode {
  return (
    <div className="feed-list" aria-busy="true" aria-label="Загрузка">
      {Array.from({ length: count }, (_, i) => (
        <div key={i} className="feed-item glass" style={{ animationDelay: `${i * 40}ms`, cursor: "default" }}>
          <Skeleton w={78} h={110} radius="var(--r-md)" />
          <div className="stack" style={{ gap: 9, paddingTop: 4 }}>
            <Skeleton h={14} w="70%" line />
            <Skeleton h={10} w="35%" line />
            <div className="row" style={{ gap: 6, marginTop: 6 }}>
              <Skeleton h={25} w={78} radius={8} />
              <Skeleton h={25} w={78} radius={8} />
            </div>
          </div>
        </div>
      ))}
    </div>
  );
}

/**
 * Skeleton rows for lists (downloads, episodes).
 * @param props.count Rows.
 * @param props.h Row height.
 */
export function RowSkeletons({ count = 4, h = 64 }: { count?: number; h?: number }): ReactNode {
  return (
    <div className="stack" aria-busy="true">
      {Array.from({ length: count }, (_, i) => (
        <Skeleton key={i} h={h} radius="var(--r-lg)" />
      ))}
    </div>
  );
}

/**
 * Empty / error state.
 * @param props.icon Icon.
 * @param props.title Heading.
 * @param props.children Extra content (buttons).
 */
export function EmptyState({ icon: Icon, title, children }: { icon: LucideIcon; title: string; children?: ReactNode }): ReactNode {
  return (
    <div className="empty">
      <span className="empty-icon">
        <Icon size={28} />
      </span>
      <div style={{ fontWeight: 600, color: "var(--text)" }}>{title}</div>
      {children}
    </div>
  );
}

/**
 * Invisible element that calls `onVisible` when scrolled into view (infinite scroll).
 * @param props.onVisible Callback.
 * @param props.disabled Stop observing.
 */
export function Sentinel({ onVisible, disabled }: { onVisible: () => void; disabled?: boolean }): ReactNode {
  const ref = useRef<HTMLDivElement | null>(null);
  const cb = useRef(onVisible);
  cb.current = onVisible;
  useEffect(() => {
    const el = ref.current;
    if (!el || disabled) return;
    const io = new IntersectionObserver((entries) => entries.some((e) => e.isIntersecting) && cb.current(), { rootMargin: "600px" });
    io.observe(el);
    return () => io.disconnect();
  }, [disabled]);
  return <div ref={ref} style={{ height: 1 }} />;
}
