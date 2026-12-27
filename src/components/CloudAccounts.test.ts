import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { beforeEach, expect, test, vi } from "vitest";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...a: unknown[]) => invoke(...a) }));

import CloudAccounts from "./CloudAccounts.svelte";
import type { Destination, CloudStatus } from "../lib/types";

const account: Destination = {
  id: "nuvem:gdrive:abc",
  label: "Google Drive (ana@gmail.com)",
  kind: { type: "cloud", provider: "gdrive" },
  root: "C:/x",
  available: true,
  free_bytes: null,
  has_backup: false,
};

function status(extra: Partial<CloudStatus> = {}): CloudStatus {
  return { destination_id: account.id, pending: 0, uploading: false, error: null, needs_login: false, ...extra };
}

function reply(available: boolean) {
  invoke.mockImplementation((cmd: string) => {
    if (cmd === "cloud_login_available") return Promise.resolve({ gdrive: available });
    if (cmd === "cloud_sign_in") return new Promise(() => {});
    return Promise.resolve(null);
  });
}

beforeEach(() => {
  invoke.mockReset();
});

test("sign in is disabled when the build has no login", async () => {
  reply(false);
  render(CloudAccounts, { destinations: [], status: [], onchanged: vi.fn() });
  expect(await screen.findByText("Login na nuvem indisponível nesta versão")).toBeTruthy();
  expect((screen.getByRole("button", { name: "Entrar com Google (Drive)" }) as HTMLButtonElement).disabled).toBe(true);
});

test("sign in shows the wait and calls the API", async () => {
  reply(true);
  render(CloudAccounts, { destinations: [], status: [], onchanged: vi.fn() });
  const button = await screen.findByRole("button", { name: "Entrar com Google (Drive)" });
  await waitFor(() => expect((button as HTMLButtonElement).disabled).toBe(false));
  await fireEvent.click(button);
  expect(invoke).toHaveBeenCalledWith("cloud_sign_in", { provider: "gdrive" });
  expect(await screen.findByText("Termine o login no navegador…")).toBeTruthy();
});

test("account shows the upload state", async () => {
  reply(true);
  const { rerender } = render(CloudAccounts, { destinations: [account], status: [status({ pending: 3 })], onchanged: vi.fn() });
  expect(await screen.findByText("3 versões esperando envio")).toBeTruthy();
  await rerender({ destinations: [account], status: [status({ needs_login: true, error: "entre de novo na conta" })], onchanged: vi.fn() });
  expect(screen.getByText("Entre de novo na conta para continuar enviando.")).toBeTruthy();
  expect(screen.getByRole("button", { name: "Entrar de novo" })).toBeTruthy();
  await rerender({ destinations: [account], status: [status()], onchanged: vi.fn() });
  expect(screen.getByText("Tudo enviado")).toBeTruthy();
});

test("sign out asks first and calls the API", async () => {
  reply(true);
  const onchanged = vi.fn();
  vi.spyOn(window, "confirm").mockReturnValue(true);
  render(CloudAccounts, { destinations: [account], status: [status()], onchanged });
  await fireEvent.click(await screen.findByRole("button", { name: "Sair de ana@gmail.com" }));
  expect(window.confirm).toHaveBeenCalledWith("Sair de ana@gmail.com? Os backups na nuvem continuam lá.");
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("cloud_sign_out", { destinationId: account.id }));
  await waitFor(() => expect(onchanged).toHaveBeenCalled());
});

test("upload now calls the API", async () => {
  reply(true);
  render(CloudAccounts, { destinations: [account], status: [status({ pending: 1 })], onchanged: vi.fn() });
  await fireEvent.click(await screen.findByRole("button", { name: "Enviar agora" }));
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("upload_now"));
});

test("cancel stops waiting for the login", async () => {
  reply(true);
  render(CloudAccounts, { destinations: [], status: [], onchanged: vi.fn() });
  const button = await screen.findByRole("button", { name: "Entrar com Google (Drive)" });
  await waitFor(() => expect((button as HTMLButtonElement).disabled).toBe(false));
  await fireEvent.click(button);
  await fireEvent.click(await screen.findByRole("button", { name: "Cancelar" }));
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("cancel_cloud_login"));
});
