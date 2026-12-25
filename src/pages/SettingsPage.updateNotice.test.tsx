import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { useState } from "react";
import { beforeEach, expect, it, vi } from "vitest";
import fixture from "../../updater-core/tests/fixtures/notice-display.json";
import { renderApp } from "../test/render";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...input: unknown[]) => invoke(...input) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => undefined }));

const { default: SettingsPage } = await import("./SettingsPage");

beforeEach(() => {
  invoke.mockReset();
  invoke.mockImplementation(async (command: string, body?: { settings?: unknown }) =>
    command === "settings_set" ? body?.settings : null,
  );
});

it("has no update notice and makes no update request on the normal Settings route", async () => {
  renderApp(<SettingsPage />, { route: "/settings" });
  expect(await screen.findByRole("heading", { name: "Настройки", level: 1 })).toBeInTheDocument();
  expect(screen.queryByRole("status", { name: "Версия AniLib" })).not.toBeInTheDocument();
  expect(invoke.mock.calls.filter(([cmd]) => String(cmd).includes("update"))).toEqual([]);
});

it("allows an offline, display-only projection to be rendered on Settings", async () => {
  renderApp(<SettingsPage updateNotice={fixture.available} />, { route: "/settings" });
  const notice = await screen.findByRole("status", { name: "Версия AniLib" });
  expect(within(notice).getByText("Доступна версия 1.1.0")).toBeInTheDocument();
  expect(within(notice).queryByRole("button")).not.toBeInTheDocument();
  expect(invoke.mock.calls.filter(([cmd]) => String(cmd).includes("update"))).toEqual([]);
});


it("withdraws the offline notice without discarding a pending ordinary settings write", async () => {
  function Fixture() {
    const [available, setAvailable] = useState(true);
    return (
      <>
        <button onClick={() => setAvailable(false)}>Скрыть тестовое уведомление</button>
        <SettingsPage updateNotice={available ? fixture.available : fixture.unavailable} />
      </>
    );
  }

  renderApp(<Fixture />, { route: "/settings" });
  const notice = await screen.findByRole("status", { name: "Версия AniLib" });
  expect(within(notice).queryByRole("link")).not.toBeInTheDocument();
  const cache = screen.getByRole("slider", { name: "Лимит кэша" });
  fireEvent.change(cache, { target: { value: "11" } });
  fireEvent.click(screen.getByRole("button", { name: "Скрыть тестовое уведомление" }));

  expect(screen.queryByRole("status", { name: "Версия AniLib" })).not.toBeInTheDocument();
  expect(cache).toHaveValue("11");
  await waitFor(() => {
    const writes = invoke.mock.calls.filter(([command]) => command === "settings_set");
    expect(writes).toHaveLength(1);
    expect(writes[0]?.[1]).toEqual({ settings: expect.objectContaining({ cacheLimitGb: 11 }) });
  });
  expect(invoke.mock.calls.filter(([command]) => String(command).includes("update"))).toEqual([]);
});

it("can show a read-only notice while an ordinary settings request is already in flight", async () => {
  let resolveWrite: ((value: unknown) => void) | undefined;
  let pendingSettings: unknown;
  invoke.mockImplementation(async (command: string, body?: { settings?: unknown }) => {
    if (command !== "settings_set") return null;
    pendingSettings = body?.settings;
    return new Promise<unknown>((resolve) => { resolveWrite = resolve; });
  });

  function Fixture() {
    const [available, setAvailable] = useState(false);
    return (
      <>
        <button onClick={() => setAvailable(true)}>Показать тестовое уведомление</button>
        <SettingsPage updateNotice={available ? fixture.available : fixture.unavailable} />
      </>
    );
  }

  renderApp(<Fixture />, { route: "/settings" });
  const cache = await screen.findByRole("slider", { name: "Лимит кэша" });
  fireEvent.change(cache, { target: { value: "16" } });
  await waitFor(() => expect(resolveWrite).toEqual(expect.any(Function)));
  expect(pendingSettings).toEqual(expect.objectContaining({ cacheLimitGb: 16 }));
  fireEvent.click(screen.getByRole("button", { name: "Показать тестовое уведомление" }));

  const notice = await screen.findByRole("status", { name: "Версия AniLib" });
  expect(within(notice).getByText("Доступна версия 1.1.0")).toBeInTheDocument();
  expect(within(notice).queryByRole("link")).not.toBeInTheDocument();
  expect(within(notice).queryByRole("button")).not.toBeInTheDocument();

  await act(async () => { resolveWrite?.(pendingSettings); });
  expect(cache).toHaveValue("16");
  expect(notice).toBeInTheDocument();
  expect(invoke.mock.calls.filter(([command]) => command === "settings_set")).toHaveLength(1);
  expect(invoke.mock.calls.filter(([command]) => String(command).includes("update"))).toEqual([]);
});

it("preserves the focused ordinary control while display-only versions change and clear", async () => {
  let setNotice: (notice: unknown) => void = () => { throw new Error("fixture not mounted"); };
  function Fixture() {
    const [notice, update] = useState<unknown>(undefined);
    setNotice = update;
    return <SettingsPage updateNotice={notice} />;
  }

  renderApp(<Fixture />, { route: "/settings" });
  const cache = await screen.findByRole("slider", { name: "Лимит кэша" });
  cache.focus();
  expect(cache).toHaveFocus();
  const before = invoke.mock.calls.filter(([command]) => command === "settings_set").length;
  for (const [notice, visibleVersion] of [
    [fixture.available, "1.1.0"],
    [{ channel: "stable", version: "1.2.0" }, "1.2.0"],
    [fixture.unavailable, undefined],
    [fixture.available, "1.1.0"],
    [undefined, undefined],
  ] as const) {
    await act(async () => { setNotice(notice); });
    expect(screen.getByRole("slider", { name: "Лимит кэша" })).toBe(cache);
    expect(cache).toHaveFocus();
    if (visibleVersion) {
      const view = screen.getByRole("status", { name: "Версия AniLib" });
      expect(within(view).getByText(`Доступна версия ${visibleVersion}`)).toBeInTheDocument();
      expect(view.querySelector("a,button,form,input,textarea,select,[tabindex]")).toBeNull();
    } else {
      expect(screen.queryByRole("status", { name: "Версия AniLib" })).not.toBeInTheDocument();
    }
  }
  expect(invoke.mock.calls.filter(([command]) => command === "settings_set")).toHaveLength(before);
  expect(invoke.mock.calls.filter(([command]) => String(command).includes("update"))).toEqual([]);
});
