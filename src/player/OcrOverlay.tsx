/**
 * Draws recognised blocks (subtle dashed frames) and their translations right next to them, using
 * the estimated text colour with an outline in the background colour – so the caption looks like
 * part of the scene rather than a generic tooltip.
 * @module player/OcrOverlay
 */
import { useEffect, useState, type ReactNode } from "react";
import { containBox, outlineShadow, placeCaption } from "../lib/ocrLayout";
import type { OcrBlock } from "../lib/types";
import { blockKey } from "./useOcr";

/** Props. */
export interface OcrOverlayProps {
  video: HTMLVideoElement | null;
  blocks: OcrBlock[];
  translations: ReadonlyMap<string, string>;
  /** Show the original text when there is no translation (translation disabled). */
  showOriginal: boolean;
}

/**
 * Tracks the video element size.
 * @param video Element.
 * @returns `[width, height]` of the element.
 */
function useElementSize(video: HTMLVideoElement | null): [number, number] {
  const [size, setSize] = useState<[number, number]>([0, 0]);
  useEffect(() => {
    if (!video) return;
    const update = (): void => setSize([video.clientWidth, video.clientHeight]);
    update();
    const ro = new ResizeObserver(update);
    ro.observe(video);
    return () => ro.disconnect();
  }, [video]);
  return size;
}

/**
 * Overlay component.
 * @param props Component props.
 */
export function OcrOverlay({ video, blocks, translations, showOriginal }: OcrOverlayProps): ReactNode {
  const [w, h] = useElementSize(video);
  if (!video || !blocks.length) return null;
  const box = containBox(w, h, video.videoWidth, video.videoHeight);
  return (
    <div className="ocr-layer" aria-live="polite">
      {blocks.map((b, i) => {
        const tr = translations.get(blockKey(b));
        const text = tr ?? (showOriginal ? b.text : "…");
        const lines = text.split("\n").length;
        const place = placeCaption(b.rect, b.lineHeight, box, lines);
        return (
          <div key={`${i}-${b.text}`}>
            <div
              className="ocr-box"
              style={{ left: box.left + b.rect.x * box.width - 3, top: box.top + b.rect.y * box.height - 3, width: b.rect.w * box.width + 6, height: b.rect.h * box.height + 6 }}
            />
            <div
              className={`ocr-caption ${tr === undefined && !showOriginal ? "pending" : ""}`}
              lang={tr ? "ru" : b.lang}
              style={{
                left: place.left,
                top: place.top,
                maxWidth: place.maxWidth,
                fontSize: place.fontSize,
                color: b.color,
                textShadow: outlineShadow(b.outline, place.fontSize > 22 ? 2 : 1),
                background: "rgba(0,0,0,0.12)",
              }}
            >
              {text}
            </div>
          </div>
        );
      })}
    </div>
  );
}
