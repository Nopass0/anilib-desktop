/**
 * Seamless Multi-Plateau 3D Parallax Cover & Episode Thumbnail component.
 *
 * - Always renders `<Img>` (without `crossOrigin`) FIRST so normal covers & episode previews appear
 *   at full speed without colliding with CSS `background-image` HTTP cache entries!
 * - Asynchronously loads a CORS-clean `ImageBitmap` + `.anlp` v3 pack in the background, then
 *   seamlessly cross-fades into crisp Catmull-Rom bicubic + CAS 3D parallax!
 *
 * @module components/ParallaxCover
 */
import { useEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";
import { imgSrc } from "../lib/img";
import {
  getCachedDepth,
  getOrCreateStudioDepth,
  loadCorsColorBitmap,
  onDepthModelInstalled,
  parallaxKey,
  probeDiskDepth,
  registerParallaxTarget,
  renderParallaxFrame,
  requestNeuralDepth,
  type ColorBitmapEntry,
  type DepthRecord,
} from "../lib/parallax";
import { useOptionalSettings } from "../state/settings";
import { Img } from "./Img";

export interface ParallaxCoverProps {
  src: string | null | undefined;
  thumbEpisodeId?: number;
  alt?: string;
  className?: string;
  style?: CSSProperties;
  eager?: boolean;
  interactive?: "self" | "parent";
}

export function ParallaxCover({
  src,
  thumbEpisodeId,
  alt = "",
  className = "",
  style,
  eager = false,
  interactive = "self",
}: ParallaxCoverProps): ReactNode {
  const settings = useOptionalSettings();
  const p = settings.parallax;
  const featureOn = thumbEpisodeId ? p.enabled && p.episodeThumbs : p.enabled;
  const motionAllowed = featureOn && !settings.reduceMotion && settings.animations !== "none";

  const rootRef = useRef<HTMLDivElement | null>(null);
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const colorRef = useRef<ColorBitmapEntry | null>(null);
  const resolvedUrlRef = useRef<string>("");
  const depthRef = useRef<DepthRecord | null>(null);
  const directorRef = useRef<ReturnType<typeof registerParallaxTarget> | null>(null);
  const inViewRef = useRef<boolean>(eager);

  const [imgLoaded, setImgLoaded] = useState(false);
  const [colorReady, setColorReady] = useState(false);
  const [depthVersion, setDepthVersion] = useState(0);
  const [canvasReady, setCanvasReady] = useState(false);
  const [cssFallback, setCssFallback] = useState(false);
  const [inView, setInView] = useState(eager);
  const [modelTick, setModelTick] = useState(0);
  inViewRef.current = inView;

  const key = parallaxKey(src, thumbEpisodeId);
  const proxiedUrl = imgSrc(src);

  useEffect(() => {
    colorRef.current = null;
    resolvedUrlRef.current = "";
    depthRef.current = key ? getCachedDepth(key, p.useDepth, p.upscale) : null;
    setImgLoaded(false);
    setColorReady(false);
    setCanvasReady(false);
    setCssFallback(false);
    setDepthVersion(depthRef.current?.version ?? 0);
  }, [key, p.useDepth, p.upscale]);

  useEffect(() => onDepthModelInstalled(() => setModelTick((n) => n + 1)), []);

  useEffect(() => {
    if (!motionAllowed) {
      setInView(false);
      return;
    }
    const el = rootRef.current;
    if (!el || typeof IntersectionObserver === "undefined") {
      setInView(true);
      return;
    }
    const io = new IntersectionObserver(
      (entries) => {
        for (const entry of entries) {
          setInView(entry.isIntersecting);
        }
      },
      { rootMargin: "140px" },
    );
    io.observe(el);
    return () => io.disconnect();
  }, [motionAllowed, key]);

  // Decode CORS-clean color bitmap + `.anlp` v3 pack in background AFTER normal `<Img>` is already displayed!
  useEffect(() => {
    const rawSrc = src ?? "";
    if (!key || !motionAllowed || !imgLoaded || !inView) return;

    let cancelled = false;

    const prepare = async (): Promise<void> => {
      // Load CORS-clean bitmap from local proxy (if needed) in parallel with depth pack lookup.
      const bmpPromise = colorRef.current
        ? Promise.resolve(colorRef.current)
        : loadCorsColorBitmap(resolvedUrlRef.current || proxiedUrl);

      const applyBoth = (bmp: ColorBitmapEntry | null, rec: DepthRecord | null): void => {
        if (cancelled) return;
        if (bmp) {
          colorRef.current = bmp;
          setColorReady(true);
        } else if (rec?.fgSource) {
          colorRef.current = { source: rec.fgSource, width: rec.fgWidth, height: rec.fgHeight };
          setColorReady(true);
        } else {
          // Headless / jsdom fallback where fetch returns 204 without bitmap:
          setColorReady(true);
        }
        if (rec) {
          depthRef.current = rec;
          setDepthVersion(rec.version);
        }
      };

      const mem = getCachedDepth(key, p.useDepth, p.upscale);
      if (mem) {
        const bmp = p.upscale && mem.fgSource ? null : await bmpPromise;
        applyBoth(bmp, mem);
        return;
      }

      if (!p.useDepth) {
        const bmp = await bmpPromise;
        applyBoth(bmp, getOrCreateStudioDepth(key, bmp?.source ?? null));
        return;
      }

      const reqOpts = { thumbEpisodeId, upscale: p.upscale, preferGpu: p.preferGpu, mode: p.renderMode };
      if (!eager) {
        const diskHit = await probeDiskDepth(rawSrc, reqOpts);
        if (cancelled) return;
        if (diskHit) {
          const bmp = p.upscale && diskHit.fgSource ? null : await bmpPromise;
          applyBoth(bmp, diskHit);
          return;
        }
      }

      const [bmp, outcome] = await Promise.all([
        bmpPromise,
        requestNeuralDepth(rawSrc, eager ? "high" : "low", reqOpts),
      ]);
      if (cancelled) return;
      if (outcome.status === "ok") {
        applyBoth(bmp, outcome.record);
      } else if (outcome.status === "unavailable") {
        applyBoth(bmp, getOrCreateStudioDepth(key, bmp?.source ?? null));
      }
    };

    void prepare();
    return () => {
      cancelled = true;
    };
  }, [key, src, proxiedUrl, thumbEpisodeId, motionAllowed, imgLoaded, inView, eager, p.useDepth, p.upscale, p.preferGpu, p.renderMode, modelTick]);

  // Register with the centralized global mouse `ParallaxDirector` once both color & depth are ready.
  useEffect(() => {
    const root = rootRef.current;
    const canvas = canvasRef.current;
    const depth = depthRef.current;
    const color = colorRef.current;

    if (!root || !motionAllowed || !imgLoaded || !colorReady || !depth || !key) {
      root?.style.setProperty("--pc-x", "0");
      root?.style.setProperty("--pc-y", "0");
      return;
    }

    const measureEl: HTMLElement = (interactive === "parent" && root.parentElement) || root;

    const syncCanvasSize = (): boolean => {
      if (!canvas) return false;
      const wCss = root.clientWidth;
      const hCss = root.clientHeight;
      if (wCss < 2 || hCss < 2) return false;
      const dpr = Math.min(window.devicePixelRatio || 1, 2);
      const w = Math.max(2, Math.min(1080, Math.round(wCss * dpr)));
      const h = Math.max(2, Math.min(1440, Math.round(hCss * dpr)));
      if (canvas.width !== w || canvas.height !== h) {
        canvas.width = w;
        canvas.height = h;
      }
      return true;
    };

    let revealed = false;

    const handleFrame = (px: number, py: number, engage: number): void => {
      const curDepth = depthRef.current ?? depth;
      const useUpscaled = p.upscale && !!curDepth.fgSource;
      const curColor = (useUpscaled ? curDepth.fgSource : color?.source) ?? curDepth.fgSource ?? null;
      const curW = useUpscaled ? curDepth.fgWidth : (color?.width ?? curDepth.fgWidth ?? 300);
      const curH = useUpscaled ? curDepth.fgHeight : (color?.height ?? curDepth.fgHeight ?? 450);
      if (canvas && curColor && syncCanvasSize()) {
        const ok = renderParallaxFrame({
          key,
          target: canvas,
          colorImg: curColor,
          colorWidth: curW,
          colorHeight: curH,
          depth: curDepth,
          pointerX: px,
          pointerY: py,
          engage,
          shiftPx: p.shift,
          intensity: p.intensity,
          sharpen: p.upscale,
          mode: p.renderMode,
          tension: p.autoEffects ? p.tension * 0.45 + curDepth.tensionScale * 0.55 : p.tension,
          autoEffects: p.autoEffects,
        });
        if (ok) {
          if (!revealed) {
            revealed = true;
            setCanvasReady(true);
          }
          return;
        }
      }
      if (!revealed) {
        revealed = true;
        setCssFallback(true);
      }
      root.style.setProperty("--pc-x", String(px * engage));
      root.style.setProperty("--pc-y", String(py * engage));
    };

    const effTension = p.autoEffects ? (p.tension ?? 0.55) * 0.45 + depth.tensionScale * 0.55 : (p.tension ?? 0.55);
    const handle = registerParallaxTarget(measureEl, inViewRef.current, handleFrame, effTension, p.autoMotion ?? true);
    directorRef.current = handle;

    const ro =
      typeof ResizeObserver !== "undefined"
        ? new ResizeObserver(() => {
            handle.markRectDirty();
          })
        : null;
    ro?.observe(root);

    return () => {
      directorRef.current = null;
      handle.dispose();
      ro?.disconnect();
    };
  }, [key, motionAllowed, imgLoaded, colorReady, depthVersion, interactive, p.shift, p.intensity, p.upscale, p.renderMode, p.tension, p.autoEffects, p.autoMotion]);

  useEffect(() => {
    directorRef.current?.setInView(inView);
  }, [inView]);

  const measureTarget = (interactive === "parent" && rootRef.current?.parentElement) || rootRef.current;
  useEffect(() => {
    const el = measureTarget ?? rootRef.current;
    if (!el || !key || !motionAllowed || !p.useDepth) return;
    const onEnter = (): void => {
      if (depthRef.current?.kind === "neural") return;
      void requestNeuralDepth(src ?? "", "high", { thumbEpisodeId, upscale: p.upscale, preferGpu: p.preferGpu }).then((out) => {
        if (out.status === "ok") {
          depthRef.current = out.record;
          setDepthVersion(out.record.version);
        }
      });
    };
    el.addEventListener("pointerenter", onEnter, { passive: true });
    return () => el.removeEventListener("pointerenter", onEnter);
  }, [key, src, thumbEpisodeId, motionAllowed, p.useDepth, p.upscale, p.preferGpu, measureTarget, imgLoaded]);

  const active = motionAllowed && (canvasReady || cssFallback);

  return (
    <div ref={rootRef} className={`parallax-cover${active ? " is-active" : ""} ${className}`} style={style}>
      <Img
        src={src}
        alt={alt}
        eager={eager}
        className="parallax-base"
        onReady={(el, resolvedUrl) => {
          resolvedUrlRef.current = resolvedUrl;
          void el;
          setImgLoaded(true);
        }}
      />
      {motionAllowed && imgLoaded ? (
        <canvas ref={canvasRef} className={`parallax-canvas${canvasReady ? " is-ready" : ""}`} aria-hidden />
      ) : null}
      {motionAllowed && cssFallback && proxiedUrl ? (
        <span className="parallax-fallback" aria-hidden>
          <span className="parallax-layer parallax-mid" style={{ backgroundImage: `url("${proxiedUrl}")` }} />
          <span className="parallax-layer parallax-front" style={{ backgroundImage: `url("${proxiedUrl}")` }} />
        </span>
      ) : null}
    </div>
  );
}
