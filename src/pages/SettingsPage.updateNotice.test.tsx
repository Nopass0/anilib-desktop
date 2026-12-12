import { screen, within } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import fixture from "../../updater-core/tests/fixtures/notice-display.json";
import { renderApp } from "../test/render";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...input: unknown[]) => invoke(...input) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => undefined }));

const { default: SettingsPage } = await import("./SettingsPage");

beforeEach(() => {
  invoke.mockReset();
  invoke.mockImplementation(async () => null);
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
