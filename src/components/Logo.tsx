/**
 * Brand mark: a graphite squircle with a fine top highlight, an off-white rounded play shape and a
 * short accent bar beneath it. Restrained and crisp at any size; only the bar follows the theme accent.
 * @module components/Logo
 */
import { useId, type ReactNode } from "react";

/**
 * Logo component.
 * @param props.size Pixel size (square).
 * @param props.animated Gently pulse the accent bar (splash screen).
 */
export function Logo({ size = 22, animated = false }: { size?: number; animated?: boolean }): ReactNode {
  const id = useId().replace(/:/g, "");
  return (
    <svg className="logo" width={size} height={size} viewBox="0 0 64 64" aria-hidden>
      <defs>
        <linearGradient id={`${id}bg`} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor="#2a2a2e" />
          <stop offset="1" stopColor="#18181b" />
        </linearGradient>
        <linearGradient id={`${id}pl`} x1="0" y1="0" x2="1" y2="1">
          <stop offset="0" stopColor="#f4f1ec" />
          <stop offset="1" stopColor="#cdc7bd" />
        </linearGradient>
      </defs>
      <path d="M32 3c19 0 29 7.5 29 29S51 61 32 61 3 53.5 3 32 13 3 32 3Z" fill={`url(#${id}bg)`} />
      <path d="M32 3.6c18.6 0 28.4 7.4 28.4 28.4" fill="none" stroke="rgba(255,255,255,0.14)" strokeWidth="1.2" strokeLinecap="round" />
      <path d="M25 20.2c0-2.8 3-4.5 5.4-3.1l15 8.9c2.4 1.4 2.4 4.8 0 6.2l-15 8.9c-2.4 1.4-5.4-.3-5.4-3.1Z" fill={`url(#${id}pl)`} />
      <rect x="22" y="47" width="20" height="3.2" rx="1.6" fill="var(--accent)" opacity="0.9">
        {animated ? <animateTransform attributeName="transform" type="translate" values="0 0;0 -1;0 0" dur="1.8s" repeatCount="indefinite" /> : null}
      </rect>
    </svg>
  );
}
