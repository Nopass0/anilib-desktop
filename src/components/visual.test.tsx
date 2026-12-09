import { fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { imgSrc, setImageBase } from "../lib/img";
import { Img } from "./Img";
import { Loader, Splash } from "./Loader";
import { Logo } from "./Logo";

afterEach(() => setImageBase(null));

describe("image proxy", () => {
  it("routes https URLs through the local proxy", () => {
    setImageBase("http://127.0.0.1:9/t/img?u=");
    expect(imgSrc("https://cover.imglib.info/a b.jpg")).toBe("http://127.0.0.1:9/t/img?u=https%3A%2F%2Fcover.imglib.info%2Fa%20b.jpg");
    expect(imgSrc("//cover.imglib.info/x.jpg")).toContain("u=https%3A%2F%2Fcover");
    expect(imgSrc("data:image/png;base64,AA")).toBe("data:image/png;base64,AA");
    expect(imgSrc(null)).toBe("");
  });

  it("falls back to direct URLs without a proxy", () => {
    expect(imgSrc("https://cover.imglib.info/a.jpg")).toBe("https://cover.imglib.info/a.jpg");
  });
});

describe("Img", () => {
  it("shows a shimmering skeleton, then fades the image in", () => {
    const { container } = render(<Img src="https://cover.imglib.info/a.jpg" />);
    const wrap = container.firstElementChild as HTMLElement;
    expect(wrap).toHaveClass("img-loading");
    fireEvent.load(container.querySelector("img") as HTMLImageElement);
    expect(wrap).toHaveClass("img-ready");
  });

  it("shows a fallback on error or missing source", () => {
    const { container } = render(<Img src="https://cover.imglib.info/broken.jpg" />);
    fireEvent.error(container.querySelector("img") as HTMLImageElement);
    expect(container.querySelector(".img-fallback")).toBeInTheDocument();
    const { container: c2 } = render(<Img src={null} />);
    expect(c2.firstElementChild).toHaveClass("img-error");
  });
});

describe("loaders and brand", () => {
  it("renders an accessible loader", () => {
    render(<Loader label="Буферизация" />);
    expect(screen.getByRole("progressbar", { name: "Буферизация" })).toBeInTheDocument();
  });

  it("splash hides when done", () => {
    const { container, rerender } = render(<Splash done={false} />);
    expect(container.querySelector(".splash")).not.toHaveClass("hide");
    rerender(<Splash done />);
    expect(container.querySelector(".splash")).toHaveClass("hide");
  });

  it("logo uses unique gradient ids per instance", () => {
    const { container } = render(
      <>
        <Logo />
        <Logo animated />
      </>,
    );
    const ids = [...container.querySelectorAll("linearGradient")].map((g) => g.id);
    expect(new Set(ids).size).toBe(ids.length);
    expect(ids).toHaveLength(2);
    expect(container.querySelectorAll('linearGradient animate[attributeName="stop-color"]')).toHaveLength(12);
    expect(container.querySelectorAll('filter animate[attributeName="opacity"]')).toHaveLength(1);
  });
});

describe("PlayerGate", () => {
  it("offers login and an explicit external fallback", async () => {
    const { PlayerGate } = await import("../player/PlayerGate");
    const onLogin = vi.fn();
    const onExternal = vi.fn();
    render(<PlayerGate reason="login" cover={null} onLogin={onLogin} onExternal={onExternal} />);
    expect(screen.getByText("Войдите, чтобы включить плеер AniLib")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: /Войти/ }));
    fireEvent.click(screen.getByRole("button", { name: /Внешний плеер/ }));
    expect(onLogin).toHaveBeenCalled();
    expect(onExternal).toHaveBeenCalled();
  });

  it("hides login for logged-in users without a direct stream", async () => {
    const { PlayerGate } = await import("../player/PlayerGate");
    render(<PlayerGate reason="no-direct" cover={null} onLogin={vi.fn()} onExternal={null} />);
    expect(screen.queryByRole("button", { name: /Войти/ })).not.toBeInTheDocument();
    expect(screen.getByText("У этой серии нет потока AniLib")).toBeInTheDocument();
  });
});
