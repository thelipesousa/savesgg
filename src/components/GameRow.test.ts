import { fireEvent, render, screen } from "@testing-library/svelte";
import { expect, test, vi } from "vitest";

import GameRow from "./GameRow.svelte";
import type { GameView } from "../lib/types";

const game = (source: string): GameView =>
  ({
    id: "meu-jogo", name: "Meu Jogo", store: "sem_loja", source, priority: "high", protections: [], files: 1,
    total_bytes: 1, last_backup: null, save_roots: [], large: false, confirmed: false, cover_url: null,
  }) as unknown as GameView;

test("a manual game can be removed after a confirmation", async () => {
  const onremove = vi.fn();
  vi.spyOn(window, "confirm").mockReturnValue(true);
  render(GameRow, { game: game("manual"), selected: false, ontoggle: vi.fn(), onremove });
  await fireEvent.click(screen.getByRole("button", { name: "Remover" }));
  expect(window.confirm).toHaveBeenCalled();
  expect(onremove).toHaveBeenCalled();
});

test("a store game cannot be removed", () => {
  render(GameRow, { game: game("manifest"), selected: false, ontoggle: vi.fn(), onremove: vi.fn() });
  expect(screen.queryByRole("button", { name: "Remover" })).toBeNull();
});

test("shows when it was played", () => {
  const g = { ...game("manifest"), last_played: new Date(Date.now() - 5 * 86400_000).toISOString() } as GameView;
  render(GameRow, { game: g, selected: false, ontoggle: vi.fn() });
  expect(screen.getByText(/^Jogado há 5 dias/)).toBeTruthy();
});
