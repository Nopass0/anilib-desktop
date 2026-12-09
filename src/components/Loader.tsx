/**
 * Loaders: gradient arc spinner with a breathing core, a page-level loader and the startup splash.
 * @module components/Loader
 */
import { useId, type ReactNode } from "react";
import { Logo } from "./Logo";

/**
 * Gradient arc spinner.
 * @param props.size Pixel size.
 * @param props.label Accessible label.
 */
export function Loader({ size = 36, label = "Загрузка" }: { size?: number; label?: string }): ReactNode {
  const id = useId().replace(/:/g, "");
  return (
    <span className="loader" role="progressbar" aria-label={label} style={{ width: size, height: size }}>
      <svg width={size} height={size} viewBox="0 0 48 48">
        <defs>
          <linearGradient id={`${id}g`} x1="0" y1="0" x2="1" y2="1">
            <stop offset="0" stopColor="var(--accent)" />
            <stop offset="0.6" stopColor="var(--accent-2)" />
            <stop offset="1" stopColor="var(--accent-3)" stopOpacity="0" />
          </linearGradient>
        </defs>
        <circle cx="24" cy="24" r="20" fill="none" stroke="rgba(255,255,255,0.07)" strokeWidth="3" />
        <circle cx="24" cy="24" r="20" fill="none" stroke={`url(#${id}g)`} strokeWidth="3" strokeLinecap="round" strokeDasharray="88 200" />
      </svg>
      <span className="orb" />
    </span>
  );
}

/**
 * Centered loader for whole pages/sections.
 * @param props.text Caption.
 */
export function PageLoader({ text = "Загружаю…" }: { text?: string }): ReactNode {
  return (
    <div className="page-loader">
      <Loader size={44} />
      <span>{text}</span>
    </div>
  );
}

/**
 * Startup splash (logo, wordmark, indeterminate bar). Fades out when `done`.
 * @param props.done Hide the splash.
 */
export function Splash({ done }: { done: boolean }): ReactNode {
  return (
    <div className={`splash ${done ? "hide" : ""}`} aria-hidden={done}>
      <div className="ambient" aria-hidden>
        <i />
        <i />
        <i />
      </div>
      <div className="splash-inner">
        <Logo size={88} animated />
        <div className="wordmark">AniLib</div>
        <div className="splash-bar">
          <i />
        </div>
      </div>
    </div>
  );
}
