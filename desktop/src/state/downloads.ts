/**
 * Download list hook: initial fetch + live updates from `downloads://changed`.
 * @module state/downloads
 */
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect } from "react";
import { onBackend } from "../lib/events";
import { ipc } from "../lib/ipc";
import type { DownloadRecord } from "../lib/types";

/** React-query key of the download list. */
export const DOWNLOADS_KEY = ["downloads"] as const;

/**
 * Live download list.
 * @returns Records (newest first).
 */
export function useDownloads(): DownloadRecord[] {
  const qc = useQueryClient();
  const { data = [] } = useQuery({ queryKey: DOWNLOADS_KEY, queryFn: ipc.downloads, staleTime: Infinity });
  useEffect(() => {
    const off = onBackend("downloads://changed", (list) => qc.setQueryData(DOWNLOADS_KEY, list)).catch(() => () => undefined);
    return () => void off.then((f) => f());
  }, [qc]);
  return data;
}

/**
 * Map of episode id → finished download (for "downloaded" marks).
 * @param list Records.
 */
export function downloadedEpisodes(list: readonly DownloadRecord[]): Map<number, DownloadRecord> {
  const m = new Map<number, DownloadRecord>();
  for (const r of list) if (r.status === "done") m.set(r.episodeId, r);
  return m;
}
