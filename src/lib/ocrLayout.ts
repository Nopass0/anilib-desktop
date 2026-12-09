/**
 * Placement of translated captions next to recognised on-screen text.
 * @module ocrLayout
 */
import type { OcrRect } from "./types";

/** Displayed video area inside the player element (letterboxing aware). */
export interface VideoBox {
  /** Offset of the picture inside the container, px. */
  left: number;
  top: number;
  /** Picture size, px. */
  width: number;
  height: number;
}

/** Where to draw a translation. */
export interface CaptionPlacement {
  left: number;
  top: number;
  maxWidth: number;
  fontSize: number;
  /** Which side of the original it was placed on. */
  side: "below" | "above" | "right" | "left";
}

/**
 * Computes the rectangle the video picture occupies inside a container with `object-fit: contain`.
 * @param containerW Container width.
 * @param containerH Container height.
 * @param videoW Intrinsic video width.
 * @param videoH Intrinsic video height.
 * @returns Picture box (whole container when the video size is unknown).
 */
export function containBox(containerW: number, containerH: number, videoW: number, videoH: number): VideoBox {
  if (videoW <= 0 || videoH <= 0 || containerW <= 0 || containerH <= 0) {
    return { left: 0, top: 0, width: Math.max(0, containerW), height: Math.max(0, containerH) };
  }
  const scale = Math.min(containerW / videoW, containerH / videoH);
  const width = videoW * scale;
  const height = videoH * scale;
  return { left: (containerW - width) / 2, top: (containerH - height) / 2, width, height };
}

/**
 * Places a caption next to an OCR block: below if there is room, otherwise above, then to the
 * right/left. Font size follows the original line height (clamped for readability).
 * @param rect Block rectangle as fractions of the frame.
 * @param lineHeight Original line height as a fraction of the frame height.
 * @param box Displayed picture box.
 * @param lines Number of caption lines expected.
 * @returns Absolute placement inside the container.
 */
export function placeCaption(rect: OcrRect, lineHeight: number, box: VideoBox, lines = 1): CaptionPlacement {
  const fontSize = Math.min(34, Math.max(13, lineHeight * box.height * 0.72));
  const x = box.left + rect.x * box.width;
  const y = box.top + rect.y * box.height;
  const w = rect.w * box.width;
  const h = rect.h * box.height;
  const need = fontSize * 1.35 * lines + 10;
  const gap = 6;
  const maxWidth = Math.max(160, Math.min(box.width * 0.6, w * 1.6));
  const clampX = (v: number): number => Math.min(Math.max(box.left + 4, v), box.left + box.width - maxWidth - 4);
  const bottomSpace = box.top + box.height - (y + h);
  if (bottomSpace >= need + gap) return { left: clampX(x), top: y + h + gap, maxWidth, fontSize, side: "below" };
  if (y - box.top >= need + gap) return { left: clampX(x), top: y - need - gap, maxWidth, fontSize, side: "above" };
  const rightSpace = box.left + box.width - (x + w);
  if (rightSpace >= 160) return { left: x + w + gap, top: y, maxWidth: Math.min(maxWidth, rightSpace - gap - 4), fontSize, side: "right" };
  return { left: Math.max(box.left + 4, x - maxWidth - gap), top: y, maxWidth, fontSize, side: "left" };
}

/**
 * Builds a text-shadow outline in the given colour (imitates outlined anime signs/subtitles).
 * @param color Outline colour.
 * @param px Thickness in px.
 * @returns CSS `text-shadow` value.
 */
export function outlineShadow(color: string, px = 2): string {
  const parts: string[] = [];
  for (let dx = -px; dx <= px; dx++) for (let dy = -px; dy <= px; dy++) if (dx || dy) parts.push(`${dx}px ${dy}px 0 ${color}`);
  return parts.join(", ");
}

/**
 * Downscales frame dimensions to fit `maxWidth` (keeps aspect ratio, even sizes).
 * @param w Video width.
 * @param h Video height.
 * @param maxWidth Limit.
 * @returns Target size.
 */
export function captureSize(w: number, h: number, maxWidth: number): { width: number; height: number } {
  if (w <= 0 || h <= 0) return { width: 0, height: 0 };
  const scale = Math.min(1, maxWidth / w);
  return { width: Math.round((w * scale) / 2) * 2, height: Math.round((h * scale) / 2) * 2 };
}
