/**
 * Image with proxying, shimmer placeholder, smooth blur-to-sharp fade-in and a graceful fallback.
 *
 * Kept intentionally free of `crossOrigin` attributes so `<img>` shares Chromium's HTTP cache
 * seamlessly with CSS `background-image` banners (`.hero-bg`, `.hc-bg`, `.ne-bg`) without CORS
 * cache-mode stalls.
 * @module components/Img
 */
import { useEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";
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
  /** Browser network fetch priority hint. */
  priority?: "high" | "low" | "auto";
  /** Optional callback fired with the decoded `<img>` element and resolved URL once loaded. */
  onReady?: (el: HTMLImageElement, resolvedUrl: string) => void;
}

/**
 * Image component.
 */
export function Img({ src, alt = "", className = "", style, eager = false, priority, onReady }: ImgProps): ReactNode {
  const [state, setState] = useState<"loading" | "ready" | "error">(src ? "loading" : "error");
  // Proxy first; on failure retry once straight from the CDN before giving up.
  const [direct, setDirect] = useState(false);
  const imgRef = useRef<HTMLImageElement | null>(null);
  const proxied = imgSrc(src);
  const url = direct ? directSrc(src) : proxied;
  useEffect(() => {
    setDirect(false);
    setState(src ? "loading" : "error");
  }, [src]);
  useEffect(() => {
    const el = imgRef.current;
    if (el && el.complete && el.naturalWidth > 0 && state === "loading") {
      setState("ready");
      onReady?.(el, url);
    }
  }, [url, state, onReady]);
  return (
    <span className={`img img-${state} ${className}`} style={style}>
      {url && state !== "error" ? (
        <img
          ref={imgRef}
          src={url}
          alt={alt}
          loading={eager ? "eager" : "lazy"}
          fetchPriority={priority ?? (eager ? "high" : "low")}
          decoding="async"
          draggable={false}
          onLoad={(e) => {
            setState("ready");
            onReady?.(e.currentTarget, url);
          }}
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
