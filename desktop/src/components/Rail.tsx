/**
 * Left navigation rail with icons and labels.
 * @module components/Rail
 */
import { BookmarkCheck, ChartColumn, Clapperboard, Compass, Download, House, LibraryBig, Settings } from "lucide-react";
import type { ReactNode } from "react";
import { NavLink } from "react-router-dom";

/** Navigation entries. */
const LINKS = [
  { to: "/", label: "Новинки", icon: House, end: true },
  { to: "/catalog", label: "Каталог", icon: Compass, end: false },
  { to: "/lists", label: "Списки", icon: LibraryBig, end: false },
  { to: "/stats", label: "Статистика", icon: ChartColumn, end: false },
  { to: "/moments", label: "Моменты", icon: BookmarkCheck, end: false },
  { to: "/clips", label: "Клипы", icon: Clapperboard, end: false },
  { to: "/downloads", label: "Загрузки", icon: Download, end: false },
] as const;

/**
 * Rail component.
 * @param props.activeDownloads Number of running downloads (badge).
 */
export function Rail({ activeDownloads = 0 }: { activeDownloads?: number }): ReactNode {
  return (
    <nav className="rail" aria-label="Навигация">
      {LINKS.map(({ to, label, icon: Icon, end }) => (
        <NavLink key={to} to={to} end={end} title={`${label} (Ctrl+${LINKS.findIndex((l) => l.to === to) + 1})`} aria-label={label} className={({ isActive }) => `rail-link${isActive ? " active" : ""}`}>
          <Icon size={19} />
          {label}
          {to === "/downloads" && activeDownloads > 0 ? (
            <span className="badge accent" style={{ position: "absolute", top: -2, right: -4, height: 15, padding: "0 4px", fontSize: 10 }}>
              {activeDownloads}
            </span>
          ) : null}
        </NavLink>
      ))}
      <div className="rail-spacer" />
      <NavLink to="/settings" title="Настройки (Ctrl+,)" aria-label="Настройки" className={({ isActive }) => `rail-link${isActive ? " active" : ""}`}>
        <Settings size={19} />
        Настройки
      </NavLink>
    </nav>
  );
}
