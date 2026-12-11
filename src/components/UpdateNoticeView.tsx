import type { ReactNode } from "react";

const stableVersion = /^(?:0|[1-9][0-9]{0,19})\.(?:0|[1-9][0-9]{0,19})\.(?:0|[1-9][0-9]{0,19})(?![\s\S])/;

/**
 * Render the presentation projection only. No commands, retries, URLs or state.
 * The caller must pass a fresh projection from the trusted native verifier.
 * This shape check is not a substitute for signature or validity checks.
 */
export function UpdateNoticeView({ notice }: { notice?: unknown }): ReactNode {
  if (typeof notice !== "object" || notice === null || Array.isArray(notice)) return null;
  if (Object.keys(notice).length !== 2 || !Object.hasOwn(notice, "channel") || !Object.hasOwn(notice, "version")) {
    return null;
  }
  const { channel, version } = notice as { channel?: unknown; version?: unknown };
  if (channel !== "stable" || typeof version !== "string" || version.length > 62 || !stableVersion.test(version)) {
    return null;
  }
  return (
    <aside className="glass panel" role="status" aria-label="Версия AniLib">
      <p className="setting-title">Доступна версия {version}</p>
      <p className="setting-desc">Стабильный канал. Автоматическая установка выключена.</p>
    </aside>
  );
}
