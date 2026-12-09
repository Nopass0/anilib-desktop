import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { player } from "../test/fixtures";

vi.mock("@tauri-apps/plugin-clipboard-manager", () => ({ writeText: vi.fn(async () => undefined), readText: vi.fn(async () => "вставка") }));

const { htmlToText, groupReplies } = await import("./Comments");
const { fillPercent, Slider } = await import("./Slider");
const { ContextMenuProvider, editItems, isEditable, useContextMenu } = await import("../state/contextMenu");
const { groupPlayers, playerLabel } = await import("../pages/WatchPage");
const { FilterPanel } = await import("../player/FilterPanel");
const { DEFAULT_SETTINGS } = await import("../state/settings");

describe("comments helpers", () => {
  it("turns HTML into safe plain text", () => {
    expect(htmlToText("<p>Привет</p><p>мир <b>!</b></p>")).toBe("Привет\nмир !");
    expect(htmlToText('<img src=x onerror="alert(1)">текст<br>строка')).toBe("текст\nстрока");
  });

  it("groups replies under roots in chronological order", () => {
    const c = (id: number, root: number | null, at: string) => ({ id, root_id: root, parent_comment: root, comment_level: 1, comment: "", created_at: at, user: null, votes: null });
    const m = groupReplies([c(3, 1, "2026-01-02"), c(2, 1, "2026-01-01"), c(4, null, "x")]);
    expect(m.get(1)?.map((x) => x.id)).toEqual([2, 3]);
    expect(m.size).toBe(1);
  });
});

describe("Slider", () => {
  it("computes fill and reports numeric values", () => {
    expect(fillPercent(5, 0, 10)).toBe(50);
    expect(fillPercent(20, 0, 10)).toBe(100);
    expect(fillPercent(1, 1, 1)).toBe(0);
    const onChange = vi.fn();
    render(<Slider label="Яркость" min={-1} max={1} value={0} format={(v) => `${v}`} onChange={onChange} />);
    const input = screen.getByRole("slider", { name: "Яркость" });
    expect(input.style.getPropertyValue("--fill")).toBe("50%");
    fireEvent.change(input, { target: { value: "0.5" } });
    expect(onChange).toHaveBeenCalledWith(0.5);
  });
});

describe("context menu", () => {
  it("knows editable fields and builds edit items", () => {
    const input = document.createElement("input");
    const ro = document.createElement("input");
    ro.readOnly = true;
    expect(isEditable(input)).toBe(true);
    expect(isEditable(ro)).toBe(false);
    expect(isEditable(document.createElement("div"))).toBe(false);
    const labels = editItems(input).map((i) => (i === "sep" ? "—" : i.label));
    expect(labels).toEqual(["Вырезать", "Копировать", "Вставить", "—", "Выделить всё"]);
  });

  /** Element with a custom menu. */
  function Target({ onRun }: { onRun: () => void }): React.ReactNode {
    const ctx = useContextMenu();
    return <div onContextMenu={ctx.handler(() => [{ label: "Действие", icon: "play", run: onRun }], "Заголовок")}>цель</div>;
  }

  it("opens element actions and uses only the devtools fallback on blank space in development", () => {
    const onRun = vi.fn();
    render(
      <ContextMenuProvider>
        <Target onRun={onRun} />
        <div>пусто</div>
      </ContextMenuProvider>,
    );
    const ev = fireEvent.contextMenu(screen.getByText("цель"));
    expect(ev).toBe(false); // default prevented
    expect(screen.getByRole("menu")).toHaveTextContent("Заголовок");
    fireEvent.click(screen.getByRole("menuitem", { name: /Действие/ }));
    expect(onRun).toHaveBeenCalled();
    expect(screen.queryByRole("menu")).not.toBeInTheDocument();

    const ev2 = fireEvent.contextMenu(screen.getByText("пусто"));
    expect(ev2).toBe(false); // native browser menu stays suppressed
    expect(screen.queryByRole("menuitem", { name: /Действие/ })).not.toBeInTheDocument();
    if (import.meta.env.DEV) {
      expect(screen.getByRole("menuitem", { name: /Инструменты разработчика/ })).toBeInTheDocument();
    } else {
      expect(screen.queryByRole("menu")).not.toBeInTheDocument();
    }
  });

  it("shows edit actions for text fields", () => {
    render(
      <ContextMenuProvider>
        <input aria-label="поле" defaultValue="текст" />
      </ContextMenuProvider>,
    );
    fireEvent.contextMenu(screen.getByLabelText("поле"));
    expect(screen.getByRole("menuitem", { name: /Вставить/ })).toBeInTheDocument();
  });
});

describe("watch helpers", () => {
  it("groups players into voice-over and subtitles", () => {
    const v = player({ id: 1 });
    const s = player({ id: 2, translation_type: { id: 1, label: "Субтитры" } });
    const [voice, subs] = groupPlayers([s, v]);
    expect(voice.map((p) => p.id)).toEqual([1]);
    expect(subs.map((p) => p.id)).toEqual([2]);
    expect(playerLabel(player({ team: null, player: "Kodik" }))).toBe("Kodik");
  });
});

describe("FilterPanel", () => {
  it("applies a preset and edits a knob", () => {
    const onChange = vi.fn();
    render(<FilterPanel filter={DEFAULT_SETTINGS.videoFilter} autoNightActive={false} onChange={onChange} />);
    fireEvent.click(screen.getByRole("radio", { name: /Ночь/ }));
    expect(onChange).toHaveBeenLastCalledWith(expect.objectContaining({ preset: "night", enabled: true }));
    fireEvent.change(screen.getByRole("slider", { name: "Резкость" }), { target: { value: "0.3" } });
    expect(onChange).toHaveBeenLastCalledWith(expect.objectContaining({ preset: "custom", sharpness: 0.3 }));
  });
});

describe("PiP parameters", () => {
  it("parses the subtitle track from the hash", async () => {
    const { parsePipHash } = await import("../windows/PipApp");
    const p = parsePipHash("#/pip?src=http%3A%2F%2F127.0.0.1%2Fa&t=12.5&title=T&sub=https%3A%2F%2Fx%2Fa.ass&fmt=ass");
    expect(p).toEqual({ src: "http://127.0.0.1/a", time: 12.5, title: "T", sub: "https://x/a.ass", fmt: "ass" });
    expect(parsePipHash("#/pip?src=a").sub).toBe("");
  });
});
