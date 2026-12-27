import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { beforeEach, expect, test, vi } from "vitest";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...a: unknown[]) => invoke(...a) }));

const check = vi.fn();
vi.mock("../lib/update", () => ({
  checkForUpdate: () => check(),
  installAndRestart: vi.fn(),
}));

import About from "./About.svelte";

beforeEach(() => {
  invoke.mockReset();
  invoke.mockResolvedValue("0.2.0");
});

test("opens the logs folder", async () => {
  render(About);
  await fireEvent.click(screen.getByRole("button", { name: "Abrir pasta de logs" }));
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("open_logs_folder"));
});

test("checking without a new version says it is up to date", async () => {
  check.mockResolvedValue({ update: null, error: null });
  render(About);
  await fireEvent.click(screen.getByRole("button", { name: "Procurar atualização" }));
  expect(await screen.findByText("Você está na versão mais recente.")).toBeTruthy();
});

test("checking with a new version shows the notice", async () => {
  check.mockResolvedValue({ update: { version: "0.2.1", body: "" }, error: null });
  render(About);
  await fireEvent.click(screen.getByRole("button", { name: "Procurar atualização" }));
  expect(await screen.findByText("Versão 0.2.1 disponível")).toBeTruthy();
});

test("a failed check does not say it is up to date", async () => {
  check.mockResolvedValue({ update: null, error: "sem internet" });
  render(About);
  await fireEvent.click(screen.getByRole("button", { name: "Procurar atualização" }));
  expect(await screen.findByText(/Não deu para procurar atualização/)).toBeTruthy();
  expect(screen.queryByText("Você está na versão mais recente.")).toBeNull();
});
