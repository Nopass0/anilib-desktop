import { beforeEach, describe, expect, it, vi } from "vitest";

const invoke = vi.fn();
/** When set, the mocked `invoke` rejects with this payload (kept outside `vi.fn` result tracking). */
let rejectWith: unknown = null;
vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...a: unknown[]) => (rejectWith ? Promise.reject(rejectWith) : invoke(...a)),
}));

const { AppError, ipc, isErrorPayload, toAppError } = await import("./ipc");

describe("ipc", () => {
  beforeEach(() => invoke.mockClear());

  it("passes camelCase args to the right command", async () => {
    invoke.mockResolvedValue({ items: [], page: 1, hasNext: false, seed: null });
    await ipc.bookmarks(21, 2, "updated_at", null);
    expect(invoke).toHaveBeenCalledWith("api_bookmarks", { folderId: 21, page: 2, sortBy: "updated_at", q: null });
  });

  it("maps backend error payloads to AppError", async () => {
    rejectWith = { kind: "auth", message: "Требуется вход", status: null };
    let caught: unknown = null;
    try {
      await ipc.folders();
    } catch (e) {
      caught = e;
    }
    expect(caught instanceof AppError).toBe(true);
    expect(caught instanceof AppError && caught.kind).toBe("auth");
    rejectWith = null;
  });

  it("sends OCR frames as raw bytes with size headers", async () => {
    invoke.mockResolvedValue({ blocks: [], unchanged: true, elapsedMs: 1 });
    const px = new Uint8Array(16);
    await ipc.ocrFrame(px, 2, 2, true);
    expect(invoke).toHaveBeenCalledWith("ocr_frame", px, { headers: { "x-width": "2", "x-height": "2", "x-force": "1", "x-ahead": "0" } });
  });

  it("normalises unknown rejections", () => {
    expect(toAppError("boom").message).toBe("boom");
    expect(toAppError(new Error("x")).kind).toBe("other");
    expect(toAppError(42).message).toBe("Неизвестная ошибка");
    expect(isErrorPayload({ kind: "io", message: "m" })).toBe(true);
    expect(isErrorPayload({ kind: 1 })).toBe(false);
  });
});
