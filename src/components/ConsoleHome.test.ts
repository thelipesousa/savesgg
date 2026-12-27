import { fireEvent, render, screen, within } from "@testing-library/svelte";
import { describe, expect, test, vi } from "vitest";
import ConsoleHome from "./ConsoleHome.svelte";
import type { GameView } from "../lib/types";

const g = (id: string, name: string): GameView => ({
  id, name, store: "steam", source: "manifest", priority: "high", protections: [], files: 1,
  total_bytes: 10, last_backup: null, save_roots: [], large: false, confirmed: false, cover_url: null,
});
const games = [g("a", "Alfa"), g("b", "Bravo"), g("c", "Charlie")];

describe("ConsoleHome", () => {
  test("the carousel lists the games", () => {
    render(ConsoleHome, { games: games, onbackup: vi.fn() });
    const list = screen.getByRole("list", { name: "Biblioteca" });
    expect(within(list).getAllByRole("listitem")).toHaveLength(3);
  });

  test("selecting in the carousel changes the featured game", async () => {
    render(ConsoleHome, { games: games, onbackup: vi.fn() });
    await fireEvent.click(screen.getByRole("button", { name: "Bravo" }));
    expect(screen.getByRole("heading", { level: 2, name: "Bravo" })).toBeTruthy();
  });

  test("the right arrow moves forward", async () => {
    render(ConsoleHome, { games: games, onbackup: vi.fn() });
    await fireEvent.keyDown(screen.getByRole("button", { name: "Alfa" }), { key: "ArrowRight" });
    expect(screen.getByRole("heading", { level: 2, name: "Bravo" })).toBeTruthy();
    expect(document.activeElement).toBe(screen.getByRole("button", { name: "Bravo" }));
  });

  test("backs up the featured game", async () => {
    const onbackup = vi.fn();
    render(ConsoleHome, { games: games, onbackup });
    await fireEvent.click(screen.getByRole("button", { name: /Fazer backup agora/ }));
    expect(onbackup).toHaveBeenCalledWith("a");
  });
});
