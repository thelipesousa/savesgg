import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { beforeEach, expect, test, vi } from "vitest";

const install = vi.fn();
vi.mock("../lib/update", () => ({
  installAndRestart: (...a: unknown[]) => install(...a),
}));

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...a: unknown[]) => invoke(...a) }));

import UpdateNotice from "./UpdateNotice.svelte";
import type { Update } from "@tauri-apps/plugin-updater";

const update = { version: "0.2.1", body: "Correções" } as unknown as Update;

beforeEach(() => {
  install.mockReset();
  invoke.mockReset();
  invoke.mockResolvedValue(false);
});

test("shows the version and the notes", () => {
  render(UpdateNotice, { update });
  expect(screen.getByText("Versão 0.2.1 disponível")).toBeTruthy();
  expect(screen.getByText("Correções")).toBeTruthy();
});

test("updating installs and shows the percentage", async () => {
  install.mockImplementation((_u: Update, onProgress: (pct: number) => void) => {
    onProgress(40);
    return new Promise(() => {});
  });
  render(UpdateNotice, { update });
  await fireEvent.click(screen.getByRole("button", { name: "Atualizar e reiniciar" }));
  expect(install).toHaveBeenCalled();
  await waitFor(() => expect(screen.getByRole("button", { name: /40%/ })).toBeTruthy());
  expect((screen.getByRole("button", { name: /40%/ }) as HTMLButtonElement).disabled).toBe(true);
});

test("portable opens the download page instead of installing", async () => {
  invoke.mockImplementation((cmd: string) => Promise.resolve(cmd === "is_portable" ? true : null));
  render(UpdateNotice, { update });
  const button = await screen.findByRole("button", { name: "Baixar a versão nova" });
  await fireEvent.click(button);
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("open_download_page"));
  expect(install).not.toHaveBeenCalled();
  expect(screen.queryByRole("button", { name: "Atualizar e reiniciar" })).toBeNull();
});
