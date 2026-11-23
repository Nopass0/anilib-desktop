/**
 * Image with proxying, shimmer placeholder, smooth blur-to-sharp fade-in and a graceful fallback.
 * @module components/Img
 */
import { useEffect, useState, type CSSProperties, type ReactNode } from "react";
import { directSrc, imgSrc } from "../lib/img";

/** Props. */
export interface ImgProps {
  /** Remote URL (proxied automatically). */
  src: string | null | undefined;
  /** Alternative text (empty for decorative images). */
  alt?: string;
  className?: string;
  style?: CSSProperties;
  /** Load eagerly (above the fold). */
  eager?: boolean;
}

/**
 * Image component.
 * @param props Component props.
 */
export function Img({ src, alt = "", className = "", style, eager = false }: ImgProps): ReactNode {
  const [state, setState] = useState<"loading" | "ready" | "error">(src ? "loading" : "error");
  // Proxy first; on failure retry once straight from the CDN before giving up.
  const [direct, setDirect] = useState(false);
  useEffect(() => {
    setDirect(false);
    setState(src ? "loading" : "error");
  }, [src]);
  const proxied = imgSrc(src);
  const url = direct ? directSrc(src) : proxied;
  return (
    <span className={`img img-${state} ${className}`} style={style}>
      {url && state !== "error" ? (
        <img
          src={url}
          alt={alt}
          loading={eager ? "eager" : "lazy"}
          decoding="async"
          draggable={false}
          onLoad={() => setState("ready")}
          onError={() => {
            if (!direct && proxied !== directSrc(src)) setDirect(true);
            else setState("error");
          }}
        />
      ) : null}
      {state === "error" ? (
        <span className="img-fallback" aria-hidden>
          <svg width="28" height="28" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.5">
            <rect x="3" y="4" width="18" height="16" rx="3" />
            <path d="m3 16 5-5 4 4 3-3 6 6" />
            <circle cx="15.5" cy="8.5" r="1.5" />
          </svg>
        </span>
      ) : null}
    </span>
  );
}
