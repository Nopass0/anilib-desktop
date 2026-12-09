/**
 * "Клипы": every saved vertical clip, filterable by title, with search and quick folder access.
 * @module pages/ClipsPage
 */
import { useQuery } from "@tanstack/react-query";
import { openPath } from "@tauri-apps/plugin-opener";
import { Film, FolderOpen } from "lucide-react";
import { useMemo, useState, type ReactNode } from "react";
import { ClipGrid } from "../components/ClipViews";
import { CardSkeletons } from "../components/ui";
import { ipc } from "../lib/ipc";

/**
 * Clips page.
 */
export default function ClipsPage(): ReactNode {
  const clips = useQuery({ queryKey: ["clips", "all"], queryFn: () => ipc.clipsList(null) });
  const dir = useQuery({ queryKey: ["clips-dir"], queryFn: ipc.clipsDir });
  const [q, setQ] = useState("");
  const [title, setTitle] = useState<number | null>(null);
  const titles = useMemo(() => {
    const m = new Map<number, string>();
    for (const c of clips.data ?? []) m.set(c.animeId, c.title);
    return [...m.entries()];
  }, [clips.data]);
  const list = (clips.data ?? []).filter((c) => (title === null || c.animeId === title) && `${c.title} ${c.caption} ${c.team}`.toLowerCase().includes(q.toLowerCase()));
  return (
    <div className="stack" style={{ gap: 16 }}>
      <div className="toolbar" style={{ marginBottom: 0 }}>
        <span className="section-icon">
          <Film size={17} />
        </span>
        <h1 className="h1" style={{ margin: 0 }}>
          Клипы
        </h1>
        <span className="dim">{clips.data?.length ?? 0}</span>
        <span className="spacer" />
        <input className="input" placeholder="Поиск по клипам" aria-label="Поиск по клипам" value={q} onChange={(e) => setQ(e.target.value)} />
        {dir.data && (
          <button className="btn sm" onClick={() => void openPath(dir.data).catch(() => undefined)}>
            <FolderOpen size={14} /> Папка клипов
          </button>
        )}
      </div>
      {titles.length > 1 && (
        <div className="chips">
          <button className={`chip ${title === null ? "on" : ""}`} onClick={() => setTitle(null)}>
            Все
          </button>
          {titles.map(([id, name]) => (
            <button key={id} className={`chip ${title === id ? "on" : ""}`} onClick={() => setTitle(id)}>
              {name}
            </button>
          ))}
        </div>
      )}
      {clips.isPending ? <CardSkeletons count={8} /> : <ClipGrid clips={list} />}
    </div>
  );
}
