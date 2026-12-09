import { screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { renderApp } from "../test/render";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...a: unknown[]) => invoke(...a) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => undefined }));

const { Comments } = await import("./Comments");

beforeEach(() => {
  invoke.mockReset();
  invoke.mockImplementation(async (cmd: string) => {
    if (cmd === "auth_status") return null;
    if (cmd === "api_comments") {
      return {
        root: [
          {
            id: 1,
            root_id: null,
            parent_comment: null,
            comment_level: 0,
            comment: "<p>Отличная серия!</p>",
            created_at: new Date().toISOString(),
            user: {
              id: 77,
              username: "Киришима",
              avatar: { url: "https://cover.imglib.info/avatar/77.jpg" },
            },
            votes: { up: 12, down: 0 },
          },
        ],
        replies: [],
        page: 1,
        hasNext: false,
      };
    }
    return null;
  });
});

describe("Comments fast loading", () => {
  it("defers network fetch until clicked and renders monogram avatars without <img>", async () => {
    const { container } = renderApp(<Comments postId={42} postType="anime" />);

    expect(screen.getByRole("button", { name: /Показать комментарии/ })).toBeInTheDocument();
    expect(invoke.mock.calls.filter(([cmd]) => cmd === "api_comments")).toHaveLength(0);

    await userEvent.click(screen.getByRole("button", { name: /Показать комментарии/ }));

    await waitFor(() => expect(screen.getByText("Отличная серия!")).toBeInTheDocument());
    expect(invoke.mock.calls.filter(([cmd]) => cmd === "api_comments")).toHaveLength(1);
    expect(screen.getByText("К")).toBeInTheDocument();
    expect(container.querySelectorAll("img")).toHaveLength(0);
  });
});
