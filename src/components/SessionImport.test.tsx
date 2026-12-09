import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, expect, it, vi } from "vitest";
import { AuthProvider, useAuth } from "../state/auth";
import { ToastProvider } from "../state/toast";
import { LoginDialog } from "./LoginDialog";

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("../lib/events", () => ({ onBackend: vi.fn().mockResolvedValue(() => {}) }));

function Account() {
  const { user, setDialogOpen } = useAuth();
  return <>
    <span data-testid="account">{user?.username ?? "Гость"}</span>
    <button onClick={() => setDialogOpen(true)}>Аккаунт</button>
    <LoginDialog />
  </>;
}

async function showImport() {
  render(<QueryClientProvider client={new QueryClient()}>
    <ToastProvider><AuthProvider><Account /></AuthProvider></ToastProvider>
  </QueryClientProvider>);
  await userEvent.click(screen.getByRole("button", { name: "Аккаунт" }));
  await userEvent.click(screen.getByRole("button", { name: "Вставить токен или JSON" }));
  return screen.getByLabelText("Токен доступа или JSON сессии");
}

beforeEach(() => invoke.mockReset());

it("passes pasted multiline JSON only on explicit submit and displays the verified profile", async () => {
  const input = '{\n"token":{"access_token":"fake.native.fixture"},\n"auth":{"username":"Unverified"}\n}';
  invoke.mockImplementation(async (cmd: string) =>
    cmd === "auth_import" ? { id: 42, username: "Verified", avatar: null } : null,
  );
  const field = await showImport();
  expect(field).toHaveAttribute("type", "password");
  fireEvent.paste(field, { clipboardData: { getData: () => input } });
  expect(invoke.mock.calls.some(([command]) => command === "auth_import")).toBe(false);
  await userEvent.click(screen.getByRole("button", { name: "Импортировать и проверить профиль" }));
  expect(invoke).toHaveBeenCalledWith("auth_import", { json: input });
  await waitFor(() => expect(screen.getByTestId("account")).toHaveTextContent("Verified"));
  expect(screen.queryByLabelText("Токен доступа или JSON сессии")).toBeNull();
});

it("retains the prior verified account on a rejected raw bearer and clears the input", async () => {
  invoke.mockImplementation(async (cmd: string) => {
    if (cmd === "auth_import") throw { kind: "auth", message: "Токен отклонён" };
    return cmd === "auth_status" ? { id: 6, username: "Prior account", avatar: null } : null;
  });
  const field = await showImport();
  await userEvent.type(field, "fake.rejected.fixture");
  await userEvent.click(screen.getByRole("button", { name: "Импортировать и проверить профиль" }));
  await waitFor(() => expect(screen.getByText("Токен отклонён")).toBeInTheDocument());
  expect(screen.getByTestId("account")).toHaveTextContent("Prior account");
  expect(field).toHaveValue("");
});
