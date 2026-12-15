import {act, render, screen, within} from "@testing-library/react";
import {expect, it} from "vitest";
import {createRoot} from "react-dom/client";
import {OfflineNotice, mount, viewMode} from "./entry";

it("opts in only to the exact synthetic preview route", () => {
  expect(viewMode("#/settings")).toBe("default");
  expect(viewMode("#/settings?fixture=available")).toBe("available");
  expect(viewMode("#/settings?fixture=withdrawn")).toBe("withdrawn");
  for (const fragment of ["#/settings?fixture=other", "#/watch?fixture=available", "#/settings?fixture=available&extra=1", "#/settings?fixture=available\n"]) {
    expect(viewMode(fragment)).toBe("unknown");
  }
});

it("marks the committed fixture mode and displays no controls", () => {
  const {rerender} = render(<OfflineNotice mode="available" />);
  expect(screen.getByRole("main").getAttribute("data-ani-offline-mode")).toBe("available");
  const notice = screen.getByRole("status", {name: "Версия AniLib"});
  expect(within(notice).getByText("Доступна версия 1.1.0").textContent).toBe("Доступна версия 1.1.0");
  expect(notice.querySelector("button,a,form,input,textarea,select,[tabindex]")).toBeNull();
  for (const mode of ["default", "withdrawn", "unknown"] as const) {
    rerender(<OfflineNotice mode={mode} />);
    expect(screen.getByRole("main").getAttribute("data-ani-offline-mode")).toBe(mode);
    expect(screen.queryByRole("status")).toBeNull();
  }
});

it("settles a real hash change before the inspector accepts the mode", () => {
  const original = window.location.href;
  const el = document.createElement("div");
  document.body.append(el);
  const root = createRoot(el);
  let cleanup = () => {};
  const setHash = (hash: string) => {
    window.history.replaceState(null, "", hash);
    window.dispatchEvent(new HashChangeEvent("hashchange"));
  };
  try {
    window.history.replaceState(null, "", "#/settings");
    act(() => { cleanup = mount(root, window); });
    expect(screen.getByRole("main").getAttribute("data-ani-offline-mode")).toBe("default");
    act(() => setHash("#/settings?fixture=available"));
    expect(screen.getByRole("status").textContent).toContain("1.1.0");
    act(() => setHash("#/settings?fixture=withdrawn"));
    expect(screen.getByRole("main").getAttribute("data-ani-offline-mode")).toBe("withdrawn");
    expect(screen.queryByRole("status")).toBeNull();
  } finally {
    cleanup();
    act(() => root.unmount());
    el.remove();
    window.history.replaceState(null, "", original);
  }
});
