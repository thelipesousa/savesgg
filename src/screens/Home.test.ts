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
