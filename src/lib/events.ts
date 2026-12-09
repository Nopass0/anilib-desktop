/**
 * Typed backend events (names mirror `src-tauri/src/events.rs`).
 * @module events
 */
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { AssetProgress, DownloadRecord, ModelProgress, User } from "./types";

/** Event name → payload type. */
export interface BackendEvents {
  "media://progress": AssetProgress[];
  "downloads://changed": DownloadRecord[];
  "auth://changed": User | null;
  "models://progress": ModelProgress;
  "models://error": { message: string };
}

/**
 * Subscribes to a backend event.
 * @param name Event name.
 * @param handler Called with the typed payload.
 * @returns Promise of an unsubscribe function.
 */
export function onBackend<K extends keyof BackendEvents>(name: K, handler: (payload: BackendEvents[K]) => void): Promise<UnlistenFn> {
  return listen<BackendEvents[K]>(name, (e) => handler(e.payload));
}
