import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Settings } from "../lib/types";
import { DEFAULT_SETTINGS, SettingsProvider } from "../state/settings";
import SettingsPage from "./SettingsPage";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));
vi.mock("../lib/events", () => ({ onBackend: async () => () => undefined }));
vi.mock("../state/auth", () => ({
  useAuth: () => ({ user: null, logout: () => undefined, setDialogOpen: () => undefined }),
}));

function renderSettings() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <MemoryRouter>
      <QueryClientProvider client={client}>
        <SettingsProvider><SettingsPage /></SettingsProvider>
      </QueryClientProvider>
    </MemoryRouter>,
  );
}

const writes = () => invoke.mock.calls.filter(([command]) => command === "settings_set");

describe("connection preference in stable Settings", () => {
  beforeEach(() => invoke.mockReset());

  it.each([3, 16])("keeps the saved value %i until an explicit slider edit", async (connections) => {
    let resolve!: (settings: Settings) => void;
    const pending = new Promise<Settings>((done) => { resolve = done; });
    invoke.mockImplementation((command: string, args?: { settings: Settings }) => {
      if (command === "settings_get") return pending;
      if (command === "settings_set") return Promise.resolve(args?.settings);
      return Promise.resolve(null);
    });

    renderSettings();
    const slider = screen.getByRole("slider", { name: "Соединения" });
    expect(slider).toHaveValue("8");
    expect(screen.getByText("Параллельных соединений: 8")).toBeInTheDocument();
    expect(writes()).toEqual([]);

    await act(async () => resolve({ ...DEFAULT_SETTINGS, theme: "warm", connections }));
    expect(screen.getByText(`Параллельных соединений: ${connections}`)).toBeInTheDocument();
    // The native slider presents the nearest editable value but loading
    // an older preference must not rewrite the value used by the backend.
    expect(slider).toHaveValue(String(Math.min(connections, 12)));
    expect(writes()).toEqual([]);

    fireEvent.change(slider, { target: { value: "7" } });
    expect(screen.getByText("Параллельных соединений: 7")).toBeInTheDocument();
    await waitFor(() => expect(writes()).toEqual([
      ["settings_set", { settings: { ...DEFAULT_SETTINGS, theme: "warm", connections: 7 } }],
    ]));
  });

  it("starts keyboard navigation inside the selected Settings card without saving", async () => {
    invoke.mockImplementation((command: string) => command === "settings_get"
      ? Promise.resolve({ ...DEFAULT_SETTINGS })
      : Promise.resolve(null));
    await act(async () => { renderSettings(); });
    const user = userEvent.setup();
    const nav = screen.getByRole("navigation", { name: "Разделы настроек" });
    const link = screen.getByRole("link", { name: "Хранилище" });
    const anchor = document.getElementById("s-store")!;
    const scroll = vi.fn();
    Object.defineProperty(anchor, "scrollIntoView", { value: scroll });
    vi.spyOn(nav, "getBoundingClientRect").mockReturnValue({ height: 64 } as DOMRect);
    link.focus();
    await user.keyboard("{Enter}");
    expect(screen.getByRole("heading", { name: "Хранилище и уведомления" })).toHaveFocus();
    expect(scroll).toHaveBeenLastCalledWith({ behavior: "auto", block: "start" });
    await user.tab();
    expect(screen.getByRole("slider", { name: "Автоочистка" })).toHaveFocus();
    await user.click(link);
    expect(link).toHaveFocus();
    expect(writes()).toEqual([]);
  });

  it("shows the Rust default without writing when IPC does not load settings", async () => {
    invoke.mockImplementation((command: string) => command === "settings_get"
      ? Promise.reject(new Error("synthetic offline settings store"))
      : Promise.resolve(null));
    await act(async () => { renderSettings(); });
    expect(screen.getByRole("slider", { name: "Соединения" })).toHaveValue("8");
    expect(writes()).toEqual([]);
  });
});
