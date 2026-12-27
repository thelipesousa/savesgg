import { fireEvent, render, screen } from "@testing-library/svelte";
import { describe, expect, test, vi } from "vitest";
import GameCover from "./GameCover.svelte";
import GameCard from "./GameCard.svelte";
import type { GameView } from "../lib/types";

function game(extra: Partial<GameView> = {}): GameView {
  return {
    id: "elden-ring",
    name: "Elden Ring",
    store: "steam",
    source: "manifest",
    priority: "high",
    protections: [],
    files: 2,
    total_bytes: 2048,
    last_backup: null,
    save_roots: ["<winAppData>/EldenRing"],
    large: false,
    confirmed: false,
    cover_url: "https://cdn.cloudflare.steamstatic.com/steam/apps/1245620/library_600x900.jpg",
    ...extra,
  };
}

describe("GameCover", () => {
  test("shows the image when there is a URL", () => {
    const { container } = render(GameCover, { game: game() });
    expect(container.querySelector("img")?.getAttribute("src")).toContain("/1245620/");
  });

  test("a broken image becomes the initial", async () => {
    const { container } = render(GameCover, { game: game() });
    await fireEvent.error(container.querySelector("img")!);
    expect(container.querySelector("img")).toBeNull();
    expect(screen.getByText("E")).toBeTruthy();
  });

  test("shows the initial without an AppID", () => {
    const { container } = render(GameCover, { game: game({ cover_url: null, name: "Skate" }) });
    expect(container.querySelector("img")).toBeNull();
    expect(screen.getByText("S")).toBeTruthy();
  });
});

describe("GameCover that changes game", () => {
  test("shows an image again after a cover failed", async () => {
    const { container, rerender } = render(GameCover, { game: game() });
    await fireEvent.error(container.querySelector("img")!);
    expect(container.querySelector("img")).toBeNull();
    await rerender({ game: game({ id: "hades", name: "Hades", cover_url: "https://cdn.cloudflare.steamstatic.com/steam/apps/1145350/library_600x900.jpg" }) });
    expect(container.querySelector("img")?.getAttribute("src")).toContain("/1145350/");
  });
});

describe("GameCard", () => {
  test("shows name, priority and selection", async () => {
    const ontoggle = vi.fn();
    render(GameCard, { game: game(), selected: false, ontoggle });
    expect(screen.getByText("Elden Ring")).toBeTruthy();
    expect(screen.getByText(/Prioridade alta/)).toBeTruthy();
    await fireEvent.click(screen.getByRole("checkbox", { name: "Selecionar Elden Ring" }));
    expect(ontoggle).toHaveBeenCalled();
  });

  test("a possible save in the grid can be confirmed or dismissed", async () => {
    const onconfirm = vi.fn();
    render(GameCard, { game: game({ source: "heuristic" }), selected: false, ontoggle: vi.fn(), onconfirm });
    expect(screen.getByText(/Possível save/)).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: /Descartar/ }));
    expect(onconfirm).toHaveBeenCalledWith(false);
  });
});
