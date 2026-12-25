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
