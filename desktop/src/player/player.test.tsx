import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { fractionAt, SeekBar } from "./SeekBar";
import { blockKey, captureFrame } from "./useOcr";

describe("SeekBar", () => {
  it("computes pointer fractions with clamping", () => {
    expect(fractionAt(150, { left: 100, width: 200 })).toBe(0.25);
    expect(fractionAt(0, { left: 100, width: 200 })).toBe(0);
    expect(fractionAt(999, { left: 100, width: 200 })).toBe(1);
    expect(fractionAt(5, { left: 0, width: 0 })).toBe(0);
  });

  it("renders cached, buffered and played layers and seeks on release", () => {
    const onSeek = vi.fn();
    const { container } = render(<SeekBar current={30} duration={120} buffered={[[0, 60]]} cached={[[0, 0.75]]} onSeek={onSeek} />);
    expect(container.querySelector(".seek-cached")).toHaveStyle({ width: "75%" });
    expect(container.querySelector(".seek-buffered")).toHaveStyle({ width: "50%" });
    expect(container.querySelector(".seek-played")).toHaveStyle({ width: "25%" });
    const slider = screen.getByRole("slider", { name: "Перемотка" });
    expect(slider).toHaveAttribute("aria-valuetext", "0:30");
    slider.getBoundingClientRect = () => ({ left: 0, width: 100, top: 0, height: 10, right: 100, bottom: 10, x: 0, y: 0, toJSON: () => ({}) });
    slider.setPointerCapture = vi.fn();
    fireEvent.pointerDown(slider, { clientX: 50, pointerId: 1 });
    fireEvent.pointerUp(slider, { clientX: 50, pointerId: 1 });
    expect(onSeek).toHaveBeenCalledWith(60);
  });
});

describe("OCR helpers", () => {
  it("keys blocks by language and text", () => {
    expect(blockKey({ lang: "ja", text: "つづく" })).toBe("ja|つづく");
  });

  it("does not capture before the video has a frame", () => {
    const v = document.createElement("video");
    expect(captureFrame(v, document.createElement("canvas"), 1600)).toBeNull();
  });
});

describe("OCR look-ahead", () => {
  it("walks ahead of playback and restarts after seeks", async () => {
    const { nextAheadTime, AHEAD_MAX } = await import("./useOcr");
    expect(nextAheadTime(-Infinity, 10)).toBeCloseTo(10.5);
    expect(nextAheadTime(10.5, 10.2)).toBeCloseTo(11);
    expect(nextAheadTime(10 + AHEAD_MAX, 10)).toBeNull();
    expect(nextAheadTime(12, 40)).toBeCloseTo(40.5);
    expect(nextAheadTime(80, 40)).toBeCloseTo(40.5);
  });
});

describe("clip montage editor", () => {
  it("adds, selects, reorders and removes fragments", async () => {
    const { renderHook, act } = await import("@testing-library/react");
    const { useClipEditor } = await import("./ClipEditor");
    const defaults = { dir: "", height: 1920, fps: 60, bitrate: 14, watermark: true, subtitles: true, transition: "fade", blurFill: true };
    const { result } = renderHook(() => useClipEditor(1400, defaults, 100));
    expect(result.current.state.segments).toHaveLength(1);
    act(() => result.current.addSegment(300));
    expect(result.current.state.segments).toHaveLength(2);
    expect(result.current.state.active).toBe(1);
    expect(result.current.state.start).toBeCloseTo(297);
    act(() => result.current.setEnd(305));
    expect(result.current.state.segments[1]?.end).toBe(305);
    act(() => result.current.moveSegment(1, -1));
    expect(result.current.state.active).toBe(0);
    expect(result.current.state.segments[0]?.end).toBe(305);
    act(() => result.current.setJoin(1, "dip"));
    expect(result.current.state.segments[1]?.join).toBe("dip");
    act(() => result.current.removeSegment(0));
    expect(result.current.state.segments).toHaveLength(1);
    act(() => result.current.removeSegment(0));
    expect(result.current.state.segments).toHaveLength(1);
  });
});

describe("montage across episodes", () => {
  it("keeps fragments of other episodes and tags new ones with the open episode", async () => {
    const { renderHook, act } = await import("@testing-library/react");
    const { useClipEditor, isLocalSegment } = await import("./ClipEditor");
    const { filmTimes } = await import("./useFilmstrip");
    const defaults = { dir: "", height: 1920, fps: 60, bitrate: 14, watermark: true, subtitles: true, transition: "fade", blurFill: true };
    const ep1: { id: number; number: string; cues: { start: number; end: number; text: string }[] } = { id: 1, number: "1", cues: [] };
    const ep2 = { id: 2, number: "2", cues: [{ start: 1, end: 2, text: "x" }] };
    const { result, rerender } = renderHook(({ ep }) => useClipEditor(1400, defaults, 100, ep), { initialProps: { ep: ep1 } });
    expect(result.current.state.segments[0]?.episodeId).toBe(1);
    rerender({ ep: ep2 });
    expect(result.current.state.activeLocal).toBe(false);
    act(() => result.current.ensureLocal(50));
    expect(result.current.state.segments).toHaveLength(2);
    expect(result.current.state.segments[1]?.episodeId).toBe(2);
    expect(result.current.state.segments[1]?.cues).toHaveLength(1);
    expect(result.current.state.activeLocal).toBe(true);
    expect(isLocalSegment({ episodeId: 1 }, 2)).toBe(false);
    expect(filmTimes(0, 10, 4)).toEqual([1.25, 3.75, 6.25, 8.75]);
  });
});
