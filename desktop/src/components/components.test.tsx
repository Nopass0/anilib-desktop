import { act, fireEvent, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { Route, Routes, useLocation } from "react-router-dom";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { anime } from "../test/fixtures";
import { renderApp } from "../test/render";
import { THEME_DEFS } from "../lib/themes";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...a: unknown[]) => invoke(...a) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => undefined }));
vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => {
    throw new Error("not in tauri");
  },
}));

const { TitleBar } = await import("./TitleBar");
const { AnimeCard } = await import("./AnimeCard");
const { SearchBox } = await import("./SearchBox");

/** Shows the current path for navigation assertions. */
function Where(): React.ReactNode {
  const l = useLocation();
  return <div data-testid="where">{l.pathname + l.search}</div>;
}

beforeEach(() => {
  invoke.mockClear();
  invoke.mockImplementation(async (cmd: string) => {
    if (cmd === "auth_status") return null;
    if (cmd === "settings_set") throw new Error("offline");
    return null;
  });
});

describe("TitleBar", () => {
  it("renders window controls and calls them", async () => {
    const controls = {
      minimize: vi.fn(async () => undefined),
      toggleMaximize: vi.fn(async () => undefined),
      close: vi.fn(async () => undefined),
      isMaximized: vi.fn(async () => false),
      onResized: vi.fn(async () => () => undefined),
    };
    renderApp(<TitleBar controls={controls} />);
    await userEvent.click(screen.getByRole("button", { name: "Свернуть" }));
    await userEvent.click(screen.getByRole("button", { name: "Развернуть" }));
    await userEvent.click(screen.getByRole("button", { name: "Закрыть" }));
    expect(controls.minimize).toHaveBeenCalled();
    expect(controls.toggleMaximize).toHaveBeenCalled();
    expect(controls.close).toHaveBeenCalled();
    expect(screen.getByRole("combobox", { name: "Поиск" })).toBeInTheDocument();
    expect(screen.getByRole("banner")).toHaveAttribute("data-tauri-drag-region");
  });

  it("picks a theme from the preview popover and applies it to <html>", async () => {
    renderApp(<TitleBar />);
    await userEvent.click(screen.getByRole("button", { name: "Выбрать тему" }));
    const options = screen.getAllByRole("radio");
    expect(options).toHaveLength(THEME_DEFS.length);
    expect(options[0]).toHaveAttribute("aria-checked", "true");
    await userEvent.click(screen.getByRole("radio", { name: /Тёплая/ }));
    expect(document.documentElement.dataset["theme"]).toBe("warm");
    expect(screen.queryByRole("radiogroup")).not.toBeInTheDocument();
  });

  it("shows the login button when logged out", async () => {
    renderApp(<TitleBar />);
    expect(await screen.findByRole("button", { name: /Войти/ })).toBeInTheDocument();
  });
});

describe("AnimeCard", () => {
  it("shows name, score, ongoing badge and navigates on click", async () => {
    renderApp(
      <Routes>
        <Route path="*" element={<><AnimeCard anime={anime()} progress={0.5} /><Where /></>} />
      </Routes>,
    );
    expect(screen.getByText("Провожающая в последний путь Фрирен")).toBeInTheDocument();
    expect(screen.getByText("9.3")).toBeInTheDocument();
    expect(screen.getByText("Онгоинг")).toBeInTheDocument();
    expect(screen.getByText("TV · 2023")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("article"));
    expect(screen.getByTestId("where")).toHaveTextContent("/title/1--frieren");
  });
});

describe("SearchBox", () => {
  it("debounces, lists results and opens with the keyboard", async () => {
    const search = vi.fn(async (q: string) => [anime({ id: 1, rus_name: `Результат ${q}` }), anime({ id: 2, slug_url: "2--two", rus_name: "Второй" })]);
    renderApp(
      <Routes>
        <Route path="*" element={<><SearchBox search={search} delay={10} /><Where /></>} />
      </Routes>,
    );
    const input = screen.getByRole("combobox", { name: "Поиск" });
    await userEvent.type(input, "фр");
    await waitFor(() => expect(screen.getByText("Результат фр")).toBeInTheDocument());
    expect(search).toHaveBeenCalledTimes(1);
    fireEvent.keyDown(input, { key: "ArrowDown" });
    fireEvent.keyDown(input, { key: "ArrowDown" });
    fireEvent.keyDown(input, { key: "Enter" });
    expect(screen.getByTestId("where")).toHaveTextContent("/title/2--two");
  });

  it("Enter without a highlight opens the catalog search", async () => {
    renderApp(
      <Routes>
        <Route path="*" element={<><SearchBox search={async () => []} delay={10} /><Where /></>} />
      </Routes>,
    );
    const input = screen.getByRole("combobox", { name: "Поиск" });
    await userEvent.type(input, "магия{Enter}");
    expect(screen.getByTestId("where")).toHaveTextContent("/catalog?q=%D0%BC%D0%B0%D0%B3%D0%B8%D1%8F");
  });

  it("Ctrl+K focuses the field", async () => {
    renderApp(<SearchBox search={async () => []} />);
    act(() => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "k", ctrlKey: true }));
    });
    expect(screen.getByRole("combobox", { name: "Поиск" })).toHaveFocus();
  });
});
