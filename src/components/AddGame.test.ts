import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { beforeEach, expect, test, vi } from "vitest";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...a: unknown[]) => invoke(...a) }));

import AddGame from "./AddGame.svelte";

// Chaves: uma função devolvida pelo beforeEach vira limpeza e o vitest a chamaria depois.
beforeEach(() => {
  invoke.mockReset();
});

test("shows the command error when adding a game", async () => {
  invoke.mockImplementation(() => Promise.reject("Já existe um jogo com esse nome"));
  render(AddGame, { onadded: vi.fn(), onclose: vi.fn() });
  await fireEvent.input(screen.getByRole("textbox", { name: "Nome do jogo" }), { target: { value: "Meu Jogo" } });
  await fireEvent.click(screen.getByRole("button", { name: "Escolher pasta do save e adicionar" }));
  expect((await screen.findByRole("alert")).textContent).toContain("Já existe um jogo com esse nome");
  expect(invoke).toHaveBeenCalledWith("add_manual_game", { name: "Meu Jogo" });
});

test("adding a game returns the new list", async () => {
  const list = [{ id: "meu-jogo" }];
  invoke.mockResolvedValue(list);
  const onadded = vi.fn();
  render(AddGame, { onadded, onclose: vi.fn() });
  await fireEvent.input(screen.getByRole("textbox", { name: "Nome do jogo" }), { target: { value: "Meu Jogo" } });
  await fireEvent.click(screen.getByRole("button", { name: "Escolher pasta do save e adicionar" }));
  await waitFor(() => expect(onadded).toHaveBeenCalledWith(list));
});
