import { afterEach, describe, expect, it, vi } from "vitest";
import { scrollSettingsSection } from "./settings-navigation";

afterEach(() => {
  document.body.innerHTML = "";
  vi.restoreAllMocks();
});

describe("Settings section navigation", () => {
  it("measures wrapped navigation again and respects reduced motion", () => {
    document.body.innerHTML = '<div class="settings"><nav class="settings-nav"><a href="#s-store">Хранилище</a></nav><div id="s-store"></div></div>';
    const nav = document.querySelector("nav")!;
    const link = document.querySelector("a")!;
    const anchor = document.getElementById("s-store")!;
    const scroll = vi.fn();
    Object.defineProperty(anchor, "scrollIntoView", { value: scroll });
    const geometry = vi.spyOn(nav, "getBoundingClientRect");
    geometry.mockReturnValue({ height: 32.5 } as DOMRect);
    scrollSettingsSection(link, false);
    expect(anchor.style.scrollMarginTop).toBe("41px");
    expect(scroll).toHaveBeenLastCalledWith({ behavior: "smooth", block: "start" });
    geometry.mockReturnValue({ height: 76.2 } as DOMRect);
    scrollSettingsSection(link, true);
    expect(anchor.style.scrollMarginTop).toBe("85px");
    expect(scroll).toHaveBeenLastCalledWith({ behavior: "auto", block: "start" });
  });

  it("does not scroll an anchor outside its own Settings container", () => {
    document.body.innerHTML = '<div class="settings"><nav class="settings-nav"><a href="#s-store">Хранилище</a></nav></div><div id="s-store"></div>';
    const anchor = document.getElementById("s-store")!;
    const scroll = vi.fn();
    Object.defineProperty(anchor, "scrollIntoView", { value: scroll });
    scrollSettingsSection(document.querySelector("a")!, false);
    expect(scroll).not.toHaveBeenCalled();
    expect(anchor.style.scrollMarginTop).toBe("");
  });
});

describe("Settings keyboard section navigation", () => {
  it("moves focus to the section heading on keyboard activation, without adding a tab stop", () => {
    document.body.innerHTML = '<div class="settings"><nav class="settings-nav"><a href="#s-store">Хранилище</a></nav><div id="s-store"></div><section><h2>Хранилище</h2><button>Очистить кэш</button></section></div>';
    const link = document.querySelector("a")!;
    const anchor = document.getElementById("s-store")!;
    const heading = document.querySelector("h2")!;
    const scroll = vi.fn();
    Object.defineProperty(anchor, "scrollIntoView", { value: scroll });
    vi.spyOn(document.querySelector("nav")!, "getBoundingClientRect").mockReturnValue({height: 64} as DOMRect);
    link.focus();
    scrollSettingsSection(link, false, true);
    expect(heading).toHaveFocus();
    expect(heading.tabIndex).toBe(-1);
    expect(scroll).toHaveBeenLastCalledWith({behavior: "auto", block: "start"});
    link.focus();
    scrollSettingsSection(link, false, false);
    expect(link).toHaveFocus();
    expect(scroll).toHaveBeenLastCalledWith({behavior: "smooth", block: "start"});
  });

  it("does not focus an unrelated heading outside the Settings card", () => {
    document.body.innerHTML = '<div class="settings"><nav class="settings-nav"><a href="#s-store">Хранилище</a></nav><div id="s-store"></div><div><h2>Unrelated</h2></div></div>';
    const link = document.querySelector("a")!;
    const anchor = document.getElementById("s-store")!;
    Object.defineProperty(anchor, "scrollIntoView", {value: vi.fn()});
    vi.spyOn(document.querySelector("nav")!, "getBoundingClientRect").mockReturnValue({height: 64} as DOMRect);
    link.focus();
    scrollSettingsSection(link, false, true);
    expect(link).toHaveFocus();
  });
});
