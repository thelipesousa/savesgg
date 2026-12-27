import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { beforeEach, describe, expect, test, vi } from "vitest";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...a: unknown[]) => invoke(...a) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));

import Settings from "./Settings.svelte";
import DriveNotice from "../components/DriveNotice.svelte";
import type { Destination } from "../lib/types";

const onedrive: Destination = {
  id: "sync:c:/users/ana/onedrive",
  label: "OneDrive",
  kind: { type: "synced_folder", provider: "one_drive" },
  root: "C:/Users/Ana/OneDrive/SavesGG Backups",
  available: true,
  free_bytes: null,
  has_backup: false,
};

function reply(settings: Record<string, unknown>) {
  invoke.mockImplementation((cmd: string) => {
    if (cmd === "get_settings") return Promise.resolve(settings);
    if (cmd === "list_destinations_cmd") return Promise.resolve([onedrive]);
    return Promise.resolve(null);
  });
}

beforeEach(() => invoke.mockReset());

describe("Settings", () => {
  test("checking a destination saves it", async () => {
    reply({ auto_destinations: [], autostart: true, auto_paused: false, keep_versions: 10 });
    render(Settings);
    const box = await screen.findByRole("checkbox", { name: /OneDrive/ });
    await fireEvent.click(box);
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("set_auto_destinations", { ids: ["sync:c:/users/ana/onedrive"] }),
    );
  });

  test("warns when there is no automatic destination", async () => {
    reply({ auto_destinations: [], autostart: true, auto_paused: false, keep_versions: 10 });
    render(Settings);
    expect(await screen.findByText(/Nenhum destino escolhido/)).toBeTruthy();
  });

  test("toggles starting with Windows", async () => {
    reply({ auto_destinations: ["sync:c:/users/ana/onedrive"], autostart: true, auto_paused: false, keep_versions: 10 });
    render(Settings);
    const box = await screen.findByRole("checkbox", { name: /Iniciar com o Windows/ });
    expect((box as HTMLInputElement).checked).toBe(true);
    await fireEvent.click(box);
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("set_autostart", { enabled: false }));
  });

  test("portable hides starting with Windows", async () => {
    reply({ auto_destinations: [], autostart: true, auto_paused: false, keep_versions: 10, portable: true });
    render(Settings);
    expect(await screen.findByText(/Versão portable/)).toBeTruthy();
    expect(screen.queryByRole("checkbox", { name: /Iniciar com o Windows/ })).toBeNull();
  });

  test("pauses the automatic backup", async () => {
    reply({ auto_destinations: [], autostart: true, auto_paused: false, keep_versions: 10, theme: "gamer", game_view: "lista", wizard_done: true });
    render(Settings);
    const box = await screen.findByRole("checkbox", { name: /Pausar backup automático/ });
    await fireEvent.click(box);
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("set_paused", { paused: true }));
  });
});

describe("Appearance", () => {
  const base = { auto_destinations: [], autostart: true, auto_paused: false, keep_versions: 10, theme: "gamer", game_view: "lista", wizard_done: true };

  test("choosing a theme saves and applies it", async () => {
    reply(base);
    render(Settings);
    await fireEvent.click(await screen.findByRole("radio", { name: /Cyberpunk/ }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("set_theme", { theme: "cyberpunk" }));
    expect(document.documentElement.dataset.theme).toBe("cyberpunk");
  });

  test("choosing the grid saves it", async () => {
    reply(base);
    render(Settings);
    await fireEvent.click(await screen.findByRole("radio", { name: /Grade/ }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("set_game_view", { view: "grade" }));
  });

  test("the current theme is checked", async () => {
    reply({ ...base, theme: "win11" });
    render(Settings);
    expect(((await screen.findByRole("radio", { name: /Windows 11/ })) as HTMLInputElement).checked).toBe(true);
  });
});

describe("DriveNotice", () => {
  test("copying calls copy_all_to with the id", async () => {
    invoke.mockResolvedValue([]);
    const pen: Destination = { ...onedrive, id: "disco:abcd1234", label: "PENDRIVE (E:)", kind: { type: "removable_drive" } };
    render(DriveNotice, { drive: pen, onclose: vi.fn() });
    expect(screen.getByText(/PENDRIVE \(E:\)/)).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: /Copiar/ }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("copy_all_to", { destinationId: "disco:abcd1234" }));
  });

  test("a drive with a backup offers an update", () => {
    const pen: Destination = { ...onedrive, id: "disco:1", label: "HD (F:)", kind: { type: "removable_drive" }, has_backup: true };
    render(DriveNotice, { drive: pen, onclose: vi.fn() });
    expect(screen.getByRole("button", { name: /Atualizar backup/ })).toBeTruthy();
  });

  test("changes how many versions to keep", async () => {
    reply({ auto_destinations: [], autostart: true, auto_paused: false, keep_versions: 10 });
    render(Settings);
    const field = await screen.findByRole("spinbutton", { name: /Versões guardadas por jogo/ });
    await fireEvent.input(field, { target: { value: "20" } });
    await fireEvent.blur(field);
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("set_keep_versions", { n: 20 }));
  });

  test("brings back a dismissed game", async () => {
    invoke.mockImplementation((cmd: string) => {
      if (cmd === "get_settings") return Promise.resolve({ auto_destinations: [], autostart: true, auto_paused: false, keep_versions: 10 });
      if (cmd === "list_destinations_cmd") return Promise.resolve([onedrive]);
      if (cmd === "ignored_games") return Promise.resolve([{ id: "pasta-x", name: "Pasta X" }]);
      return Promise.resolve(null);
    });
    render(Settings);
    await fireEvent.click(await screen.findByRole("button", { name: "Trazer de volta Pasta X" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("confirm_heuristic", { gameId: "pasta-x", keep: true }));
  });
});
