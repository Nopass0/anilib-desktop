/**
 * Episode thumbnails: a random frame of each episode, grabbed once in low quality through the
 * local proxy (only a few MB are fetched thanks to Range requests), compressed to a small JPEG and
 * cached on disk by the backend. Generation runs one episode at a time in the background.
 * @module thumbs
 */
import { useEffect, useRef, useState } from "react";
import { ipc } from "./ipc";
import { resolveDirect } from "./source";
import type { Episode } from "./types";

/** Thumbnail size. */
export const THUMB_W = 384;
/** Thumbnail size. */
export const THUMB_H = 216;

/**
 * Deterministic pseudo-random position (fraction of the duration) for an episode, so a re-generated
 * thumbnail looks the same, but different episodes get different moments (avoids openings).
 * @param episodeId Episode id.
 * @returns Fraction in `[0.3, 0.7)`.
 */
export function framePosition(episodeId: number): number {
  let x = Math.imul(episodeId, 2654435761) >>> 0;
  // XOR yields a signed 32-bit value in JS; `>>> 0` keeps it unsigned so the modulo stays positive.
  x = (x ^ (x >>> 16)) >>> 0;
  return 0.3 + (x % 1000) / 2500;
}

/**
 * Waits for a media event (or rejects on error / timeout).
 * @param el Element.
 * @param event Event name.
 * @param ms Timeout.
 */
function once(el: HTMLMediaElement, event: string, ms = 20_000): Promise<void> {
  return new Promise((resolve, reject) => {
    const t = window.setTimeout(() => (cleanup(), reject(new Error(`timeout: ${event}`))), ms);
    const ok = (): void => (cleanup(), resolve());
    const fail = (): void => (cleanup(), reject(new Error("media error")));
    const cleanup = (): void => {
      window.clearTimeout(t);
      el.removeEventListener(event, ok);
      el.removeEventListener("error", fail);
    };
    el.addEventListener(event, ok);
    el.addEventListener("error", fail);
  });
}

/**
 * Grabs one frame of a stream as JPEG bytes.
 * @param streamUrl Local proxy URL.
 * @param position Fraction of the duration.
 * @returns JPEG bytes.
 */
export async function grabFrame(streamUrl: string, position: number): Promise<Uint8Array> {
  const v = document.createElement("video");
  v.crossOrigin = "anonymous";
  v.muted = true;
  v.preload = "metadata";
  v.src = streamUrl;
  try {
    await once(v, "loadedmetadata");
    v.currentTime = Math.max(1, v.duration * position);
    await once(v, "seeked");
    const c = document.createElement("canvas");
    c.width = THUMB_W;
    c.height = THUMB_H;
    const ctx = c.getContext("2d");
    if (!ctx) throw new Error("no 2d context");
    ctx.drawImage(v, 0, 0, THUMB_W, THUMB_H);
    const blob = await new Promise<Blob | null>((r) => c.toBlob(r, "image/jpeg", 0.74));
    if (!blob) throw new Error("encode failed");
    return new Uint8Array(await blob.arrayBuffer());
  } finally {
    v.removeAttribute("src");
    v.load();
  }
}

/** Global serial queue so pages never generate in parallel. */
let chain: Promise<unknown> = Promise.resolve();

/**
 * Hook: thumbnail URLs for episodes; missing ones are generated in the background.
 * @param episodes Episodes to show (only the first `limit` are generated).
 * @param enabled Generate missing thumbnails (requires login for direct sources).
 * @param limit Max episodes to generate per mount.
 * @returns Map episode id → image URL.
 */
export function useEpisodeThumbs(episodes: readonly Episode[], enabled: boolean, limit = 30): ReadonlyMap<number, string> {
  const [urls, setUrls] = useState<Map<number, string>>(new Map());
  const key = episodes.map((e) => e.id).join(",");
  const alive = useRef(true);

  useEffect(() => {
    alive.current = true;
    const ids = episodes.map((e) => e.id);
    if (!ids.length) return;
    void (async () => {
      let base: string;
      let have: number[];
      try {
        [base, have] = await Promise.all([ipc.thumbBase(), ipc.thumbsExisting(ids)]);
      } catch {
        return;
      }
      if (!alive.current) return;
      setUrls(new Map(have.map((id) => [id, base + id])));
      if (!enabled) return;
      const haveSet = new Set(have);
      const todo = episodes.filter((e) => !haveSet.has(e.id)).slice(0, limit);
      for (const ep of todo) {
        chain = chain.then(async () => {
          if (!alive.current) return;
          try {
            const src = await resolveDirect({ episode: ipc.episode, resolve: ipc.resolveVideo }, ep.id, { team: null, translationType: null }, 360);
            if (!src || !alive.current) return;
            const stream = await ipc.openStream(src.url, true);
            const jpeg = await grabFrame(stream.streamUrl, framePosition(ep.id));
            await ipc.thumbSave(jpeg, ep.id);
            if (alive.current) setUrls((m) => new Map(m).set(ep.id, `${base}${ep.id}?v=${Date.now()}`));
          } catch {
            /* skip this episode */
          }
        });
      }
    })();
    return () => {
      alive.current = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps -- `key` captures the episode list
  }, [key, enabled, limit]);

  return urls;
}
