import { render, screen, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import fixture from "../../updater-core/tests/fixtures/notice-display.json";
import { UpdateNoticeView } from "./UpdateNoticeView";

describe("Stable settings update notice", () => {
  it("renders only display fields from the offline signed fixture, and clears promptly", () => {
    const { rerender } = render(<UpdateNoticeView notice={fixture.available} />);
    const notice = screen.getByRole("status", { name: "Версия AniLib" });
    expect(within(notice).getByText("Доступна версия 1.1.0")).toBeInTheDocument();
    expect(within(notice).getByText(/Автоматическая установка выключена/)).toBeInTheDocument();
    expect(within(notice).queryByRole("link")).not.toBeInTheDocument();
    expect(within(notice).queryByRole("button")).not.toBeInTheDocument();
    rerender(<UpdateNoticeView notice={fixture.unavailable} />);
    expect(screen.queryByRole("status")).not.toBeInTheDocument();
  });

  it.each([
    undefined,
    { channel: "experimental", version: "1.1.0-experimental.1" },
    { channel: "stable", version: "1.1.0+build" },
    { channel: "stable", version: "01.1.0" },
    { ...fixture.available, asset_url: "https://example.invalid/setup" },
    { channel: "stable", version: "\n1.1.0" },
    { channel: "stable", version: "1.1.0\n" },
  ])("renders nothing for %j", (notice) => {
    render(<UpdateNoticeView notice={notice} />);
    expect(screen.queryByRole("status")).not.toBeInTheDocument();
  });
});
