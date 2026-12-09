/**
 * Thin wrapper over the Tauri window API used by the custom title bar (easy to mock in tests).
 * @module window
 */
import { getCurrentWindow } from "@tauri-apps/api/window";

/** Window operations needed by the UI. */
export interface WindowControls {
  /** Minimise. */
  minimize: () => Promise<void>;
  /** Maximise ↔ restore. */
  toggleMaximize: () => Promise<void>;
  /** Close (exits the app). */
  close: () => Promise<void>;
  /** @returns Whether the window is maximised. */
  isMaximized: () => Promise<boolean>;
  /**
   * Subscribes to resize events.
   * @param cb Callback.
   * @returns Unsubscribe.
   */
  onResized: (cb: () => void) => Promise<() => void>;
}

/**
 * Returns controls bound to the current window; falls back to no-ops outside Tauri (browser preview).
 * @returns Window controls.
 */
export function windowControls(): WindowControls {
  try {
    const w = getCurrentWindow();
    return {
      minimize: () => w.minimize(),
      toggleMaximize: () => w.toggleMaximize(),
      close: () => w.close(),
      isMaximized: () => w.isMaximized(),
      onResized: (cb) => w.onResized(() => cb()),
    };
  } catch {
    const noop = async (): Promise<void> => undefined;
    return { minimize: noop, toggleMaximize: noop, close: noop, isMaximized: async () => false, onResized: async () => () => undefined };
  }
}
