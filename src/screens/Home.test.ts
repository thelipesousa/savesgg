import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { beforeEach, expect, test, vi } from "vitest";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...a: unknown[]) => invoke(...a) }));
const listeners: Record<string, (e: { payload: unknown }) => void> = {};
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn((name: string, cb: (e: { payload: unknown }) => void) => {
    listeners[name] = cb;
    return Promise.resolve(() => {});
  }),
}));

import { listen } from "@tauri-apps/api/event";
import Home from "./Home.svelte";

const game = (id: string, name: string) => ({
  id, name, store: "steam", source: "manifest", priority: "high", protections: [], files: 1,
  total_bytes: 1, last_backup: null, save_roots: [], large: false, confirmed: false, cover_url: null,
});

beforeEach(() => invoke.mockReset());

test("shows the scan the engine already made, without a click", async () => {
  invoke.mockImplementation((cmd: string) => {
    if (cmd === "cached_scan") return Promise.resolve([game("a", "Alfa"), game("b", "Bravo")]);
    return Promise.resolve(null);
  });
  render(Home);
  expect(await screen.findByText("Alfa")).toBeTruthy();
  expect(screen.getByText("Bravo")).toBeTruthy();
  expect(invoke).not.toHaveBeenCalledWith("scan");
});

test("asks for a scan when there is none", async () => {
  invoke.mockResolvedValue(null);
  render(Home);
  expect(await screen.findByRole("button", { name: "Escanear PC" })).toBeTruthy();
});

test("updates when the engine finishes the scan after opening", async () => {
  invoke.mockResolvedValue(null);
  render(Home);
  await screen.findByRole("button", { name: "Escanear PC" });
  listeners["scan-finished"]({ payload: [game("c", "Charlie")] });
  expect(await screen.findByText("Charlie")).toBeTruthy();
});

test("removing a manual game uses the list the engine rebuilt", async () => {
  const manual = { ...game("meu-jogo", "Meu Jogo"), source: "manual" };
  invoke.mockImplementation((cmd: string) => {
    if (cmd === "cached_scan") return Promise.resolve([manual, game("b", "Bravo")]);
    if (cmd === "remove_manual_game") return Promise.resolve([game("b", "Bravo")]);
    return Promise.resolve(null);
  });
  vi.spyOn(window, "confirm").mockReturnValue(true);
  render(Home);
  await fireEvent.click(await screen.findByRole("button", { name: "Remover" }));
  await waitFor(() => expect(screen.queryByText("Meu Jogo")).toBeNull());
  expect(invoke).toHaveBeenCalledWith("remove_manual_game", { gameId: "meu-jogo" });
  expect(screen.getByText("Bravo")).toBeTruthy();
});

test("says it is searching while the engine makes the first scan", async () => {
  invoke.mockImplementation((cmd: string) => Promise.resolve(cmd === "auto_status" ? { scanning: true } : null));
  render(Home);
  expect(await screen.findByText(/Procurando os saves/)).toBeTruthy();
  const button = screen.getByRole("button", { name: "Escaneando…" }) as HTMLButtonElement;
  expect(button.disabled).toBe(true);
  listeners["scan-finished"]({ payload: [game("c", "Charlie")] });
  expect(await screen.findByText("Charlie")).toBeTruthy();
});

test("offers the scan button again when the first scan fails", async () => {
  invoke.mockImplementation((cmd: string) => Promise.resolve(cmd === "auto_status" ? { scanning: true } : null));
  render(Home);
  await screen.findByText(/Procurando os saves/);
  listeners["auto-status"]({ payload: { scanning: false, last_error: "sem lista" } });
  const button = (await screen.findByRole("button", { name: "Escanear PC" })) as HTMLButtonElement;
  expect(button.disabled).toBe(false);
});

test("picks up a scan that finished before the screen was listening", async () => {
  let done = false;
  invoke.mockImplementation((cmd: string) => {
    if (cmd === "auto_status") return Promise.resolve({ scanning: true });
    return Promise.resolve(cmd === "cached_scan" && done ? [game("a", "Alfa")] : null);
  });
  render(Home);
  await screen.findByText(/Procurando os saves/);
  done = true;
  listeners["auto-status"]({ payload: { scanning: false } });
  expect(await screen.findByText("Alfa")).toBeTruthy();
});

test("only asks for the current state after it is listening", async () => {
  // A busca termina antes de a tela ouvir: o aviso se perde, mas a pergunta vem depois dele.
  let ready = () => {};
  vi.mocked(listen).mockImplementationOnce(() => new Promise((done) => (ready = () => done(() => {}))));
  let finished = false;
  invoke.mockImplementation((cmd: string) => {
    if (cmd === "auto_status") return Promise.resolve({ scanning: !finished });
    return Promise.resolve(cmd === "cached_scan" && finished ? [game("a", "Alfa")] : null);
  });
  render(Home);
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("get_settings"));
  finished = true;
  ready();
  expect(await screen.findByText("Alfa")).toBeTruthy();
});

test("a game dismissed during the scan does not come back", async () => {
  let finished = false;
  invoke.mockImplementation((cmd: string) =>
    Promise.resolve(cmd === "cached_scan" && finished ? [game("b", "Bravo")] : null),
  );
  render(Home);
  await screen.findByRole("button", { name: "Escanear PC" });
  finished = true;
  listeners["scan-finished"]({ payload: [game("a", "Descartado"), game("b", "Bravo")] });
  expect(await screen.findByText("Bravo")).toBeTruthy();
  expect(screen.queryByText("Descartado")).toBeNull();
});
