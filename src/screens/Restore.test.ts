import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { beforeEach, describe, expect, test, vi } from "vitest";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...a: unknown[]) => invoke(...a) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));

import Restore from "./Restore.svelte";
import type { Destination, GameSnapshotsView } from "../lib/types";

const pendrive: Destination = {
  id: "disco:00000001",
  label: "Pendrive",
  kind: { type: "removable_drive" },
  root: "E:/",
  available: true,
  free_bytes: null,
  has_backup: true,
};

function snap(stem: string, extra: Partial<GameSnapshotsView["snapshots"][number]> = {}) {
  return { stem, created: `2026-11-2${stem.length % 9}T10:00:00Z`, pinned: false, total_bytes: 10, safety: false, ...extra };
}

let games: GameSnapshotsView[] = [];
const extras: Record<string, (args: Record<string, unknown>) => unknown> = {};

function reply() {
  invoke.mockImplementation((cmd: string, args: Record<string, unknown>) => {
    if (cmd === "list_destinations_cmd") return Promise.resolve([pendrive]);
    if (cmd === "list_snapshots") return Promise.resolve(games);
    if (extras[cmd]) return Promise.resolve(extras[cmd](args));
    return Promise.resolve(null);
  });
}

async function openPendrive() {
  render(Restore);
  await fireEvent.click(await screen.findByRole("button", { name: /Pendrive/ }));
}

beforeEach(() => {
  invoke.mockReset();
  for (const k of Object.keys(extras)) delete extras[k];
  games = [];
});

describe("Restore", () => {
  test("a safety version has its own badge and is not the latest", async () => {
    games = [
      {
        game_id: "hades",
        game_name: "Hades",
        snapshots: [
          snap("2026-11-21_10-00-00", { created: "2026-11-21T10:00:00Z", safety: true, pinned: true }),
          snap("2026-11-20_10-00-00", { created: "2026-11-20T10:00:00Z" }),
        ],
      },
    ];
    reply();
    await openPendrive();
    expect(await screen.findByText("versão de segurança")).toBeTruthy();
    const versions = screen.getAllByRole("listitem").filter((li) => li.parentElement?.classList.contains("versions"));
    const items = versions.filter((li) => li.textContent?.includes("mais recente"));
    expect(items).toHaveLength(1);
    expect(items[0].textContent).not.toContain("versão de segurança");
  });

  test("checks all and restores the selected games", async () => {
    games = [
      { game_id: "hades", game_name: "Hades", snapshots: [snap("2026-11-20_10-00-00")] },
      { game_id: "celeste", game_name: "Celeste", snapshots: [snap("2026-11-20_11-00-00")] },
    ];
    extras.restore_many = () => [];
    reply();
    await openPendrive();
    const hades = await screen.findByRole("checkbox", { name: /Hades/ });
    const celeste = screen.getByRole("checkbox", { name: /Celeste/ });
    expect((hades as HTMLInputElement).checked).toBe(true);
    expect((celeste as HTMLInputElement).checked).toBe(true);
    expect(screen.getByRole("button", { name: "Restaurar selecionados (2)" })).toBeTruthy();
    await fireEvent.click(celeste);
    await fireEvent.click(screen.getByRole("button", { name: "Restaurar selecionados (1)" }));
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("restore_many", { destinationId: "disco:00000001", gameIds: ["hades"] }),
    );
  });

  test("shows the summary by result", async () => {
    games = [
      { game_id: "hades", game_name: "Hades", snapshots: [snap("2026-11-20_10-00-00")] },
      { game_id: "celeste", game_name: "Celeste", snapshots: [snap("2026-11-20_11-00-00")] },
    ];
    extras.restore_many = () => [
      { game_id: "hades", game_name: "Hades", result: { type: "restored", files: 3, safety: null } },
      { game_id: "celeste", game_name: "Celeste", result: { type: "needs_folder", missing: 1 } },
    ];
    extras.plan_restore = () => ({ game_id: "celeste", game_name: "Celeste", stem: "2026-11-20_11-00-00", items: [], conflicts: 0, unresolved: 1 });
    reply();
    await openPendrive();
    await fireEvent.click(await screen.findByRole("button", { name: /Restaurar selecionados/ }));
    expect(await screen.findByText("1 restaurado")).toBeTruthy();
    const summary = screen.getByRole("region", { name: "Resumo da restauração" });
    expect(summary.textContent).toContain("Celeste");
    await fireEvent.click(screen.getByRole("button", { name: "Escolher pasta para Celeste" }));
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("plan_restore", {
        destinationId: "disco:00000001",
        gameId: "celeste",
        stem: "2026-11-20_11-00-00",
      }),
    );
  });

  test("opens a loose folder and lists its backups", async () => {
    games = [{ game_id: "hades", game_name: "Hades", snapshots: [snap("2026-11-20_10-00-00")] }];
    extras.open_backup_folder = () => ({
      id: "aberta:d:/backup antigo",
      label: "Pasta escolhida",
      kind: { type: "local_folder" },
      root: "D:/Backup antigo",
      available: true,
      free_bytes: null,
      has_backup: true,
    });
    reply();
    render(Restore);
    await fireEvent.click(await screen.findByRole("button", { name: "Procurar backup em outra pasta…" }));
    expect(await screen.findByText("Pasta escolhida")).toBeTruthy();
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("list_snapshots", { destinationId: "aberta:d:/backup antigo" }),
    );
  });

  test("a folder without a backup shows the error", async () => {
    reply();
    invoke.mockImplementation((cmd: string) => {
      if (cmd === "list_destinations_cmd") return Promise.resolve([pendrive]);
      if (cmd === "open_backup_folder") return Promise.reject("Nenhum backup do SavesGG nesta pasta");
      return Promise.resolve(null);
    });
    render(Restore);
    await fireEvent.click(await screen.findByRole("button", { name: "Procurar backup em outra pasta…" }));
    expect((await screen.findByRole("alert")).textContent).toContain("Nenhum backup do SavesGG nesta pasta");
  });

  test("pinning a version calls the API and reloads", async () => {
    games = [{ game_id: "hades", game_name: "Hades", snapshots: [snap("2026-11-20_10-00-00")], keep: null }];
    reply();
    await openPendrive();
    await fireEvent.click(await screen.findByRole("button", { name: "Fixar" }));
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("set_pinned_cmd", {
        destinationId: "disco:00000001",
        gameId: "hades",
        stem: "2026-11-20_10-00-00",
        pinned: true,
      }),
    );
  });

  test("keeps versions per game", async () => {
    games = [{ game_id: "hades", game_name: "Hades", snapshots: [snap("2026-11-20_10-00-00")], keep: null }];
    reply();
    await openPendrive();
    const sel = await screen.findByRole("combobox", { name: "Versões guardadas de Hades" });
    await fireEvent.change(sel, { target: { value: "5" } });
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("set_game_keep", { gameId: "hades", n: 5 }));
  });

  test("a running batch blocks changing destination and versions", async () => {
    games = [{ game_id: "hades", game_name: "Hades", snapshots: [snap("2026-11-20_10-00-00")], keep: null }];
    extras.restore_many = () => new Promise(() => {});
    reply();
    await openPendrive();
    await fireEvent.click(await screen.findByRole("button", { name: /Restaurar selecionados/ }));
    await waitFor(() =>
      expect((screen.getByRole("button", { name: /Pendrive/ }) as HTMLButtonElement).disabled).toBe(true),
    );
    expect((screen.getByRole("button", { name: "Fixar" }) as HTMLButtonElement).disabled).toBe(true);
    expect((screen.getByRole("button", { name: "Restaurar" }) as HTMLButtonElement).disabled).toBe(true);
    expect((screen.getByRole("button", { name: "Procurar backup em outra pasta…" }) as HTMLButtonElement).disabled).toBe(true);
  });

  test("a cloud account pulls before listing", async () => {
    const cloudAccount: Destination = {
      id: "nuvem:gdrive:abc",
      label: "Google Drive (ana@gmail.com)",
      kind: { type: "cloud", provider: "gdrive" },
      root: "C:/x",
      available: true,
      free_bytes: null,
      has_backup: true,
    };
    const order: string[] = [];
    invoke.mockImplementation((cmd: string) => {
      order.push(cmd);
      if (cmd === "list_destinations_cmd") return Promise.resolve([cloudAccount]);
      if (cmd === "list_snapshots") return Promise.resolve([]);
      return Promise.resolve(0);
    });
    render(Restore);
    await fireEvent.click(await screen.findByRole("button", { name: /Google Drive/ }));
    await waitFor(() => expect(order).toContain("list_snapshots"));
    expect(order.indexOf("pull_from_cloud")).toBeGreaterThan(-1);
    expect(order.indexOf("pull_from_cloud")).toBeLessThan(order.indexOf("list_snapshots"));
  });

  test("a cloud account shows up without a backup on this PC", async () => {
    const cloudAccount: Destination = {
      id: "nuvem:gdrive:abc",
      label: "Google Drive (ana@gmail.com)",
      kind: { type: "cloud", provider: "gdrive" },
      root: "C:/x",
      available: true,
      free_bytes: null,
      has_backup: false,
    };
    invoke.mockImplementation((cmd: string) => {
      if (cmd === "list_destinations_cmd") return Promise.resolve([cloudAccount, { ...pendrive, has_backup: false }]);
      return Promise.resolve([]);
    });
    render(Restore);
    expect(await screen.findByRole("button", { name: /Google Drive/ })).toBeTruthy();
    expect(screen.queryByRole("button", { name: /Pendrive/ })).toBeNull();
  });
});
