import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { beforeEach, describe, expect, test, vi } from "vitest";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...a: unknown[]) => invoke(...a) }));

import PcToPs5 from "./PcToPs5.svelte";
import type { Gta6ExportRow, Gta6Inspection, Gta6Status } from "../../lib/types";

function makeRow(slot: string, title: string, extra: Partial<Gta6ExportRow> = {}): Gta6ExportRow {
  return {
    slot,
    title,
    saved_at: "2026-12-26T14:10:00Z",
    ps5_saved_at: "2026-12-20T15:30:00Z",
    autosave: false,
    status: "ready",
    ...extra,
  };
}

const inspection: Gta6Inspection = { source_name: "saves-ps5.zip", saves: [], notes: [] };

let statusMock: Gta6Status;
const extras: Record<string, (args: Record<string, unknown>) => unknown> = {};

function setupInvoke() {
  invoke.mockImplementation((cmd: string, args: Record<string, unknown> = {}) => {
    if (extras[cmd]) return extras[cmd](args);
    if (cmd === "gta6_status") return Promise.resolve(statusMock);
    return Promise.resolve(null);
  });
}

function normalized(el: Element): string {
  return (el.textContent ?? "").replace(/\s+/g, " ");
}

beforeEach(() => {
  invoke.mockReset();
  for (const k of Object.keys(extras)) delete extras[k];
  statusMock = {
    keys_ready: true,
    targets: [
      { target: "vodka", folder: "C:/Games/VODKA/Saves" },
      { target: "victory", folder: "C:/Games/Victory/Saves" },
    ],
    conversions: [],
  };
  extras.gta6_inspect = () => Promise.resolve(inspection);
});

describe("PcToPs5", () => {
  test("generates the files with the checked saves", async () => {
    extras.gta6_export_preview = () =>
      Promise.resolve([makeRow("SARC0000", "Alfa"), makeRow("SARC0001", "Beta")]);
    extras.gta6_export = () =>
      Promise.resolve({ folder: "C:/Out/ps5", files: ["a.zip", "b.zip"] });
    setupInvoke();

    render(PcToPs5);
    await screen.findByText("Alfa");
    expect(screen.getByText("saves-ps5.zip")).toBeTruthy();

    await fireEvent.click(screen.getByRole("button", { name: "Gerar arquivos para o PS5" }));
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("gta6_export", {
        target: "vodka",
        slots: ["SARC0000", "SARC0001"],
        allowOlder: false,
      }),
    );
    const status = await screen.findByRole("status");
    expect(normalized(status)).toContain("2 saves prontos em C:/Out/ps5.");
    expect(normalized(status)).toContain("COMO ENVIAR AO PS5.txt");
  });

  test("a newer PS5 save starts unchecked and asks before being included", async () => {
    extras.gta6_export_preview = () =>
      Promise.resolve([
        makeRow("SARC0000", "Alfa"),
        makeRow("SARC0001", "Beta", { status: "older_than_ps5" }),
      ]);
    extras.gta6_export = () => Promise.resolve({ folder: "C:/Out/ps5", files: ["a.zip"] });
    setupInvoke();

    render(PcToPs5);
    await screen.findByText("Beta");
    expect(screen.getByText("O do PS5 é mais novo")).toBeTruthy();

    const older = screen.getByRole("checkbox", { name: /Beta/ }) as HTMLInputElement;
    expect(older.checked).toBe(false);
    expect(older.disabled).toBe(false);

    await fireEvent.click(older);
    expect(older.checked).toBe(true);
    await fireEvent.click(screen.getByRole("button", { name: "Gerar arquivos para o PS5" }));

    const dialog = await screen.findByRole("dialog");
    expect(normalized(dialog)).toContain("progresso mais novo do PS5 será trocado");
    expect(document.activeElement).toBe(screen.getByRole("button", { name: "Cancelar" }));

    await fireEvent.keyDown(window, { key: "Escape" });
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(invoke).not.toHaveBeenCalledWith("gta6_export", expect.anything());

    await fireEvent.click(screen.getByRole("button", { name: "Gerar arquivos para o PS5" }));
    await screen.findByRole("dialog");
    await fireEvent.click(screen.getByRole("button", { name: "Gerar mesmo assim" }));
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("gta6_export", {
        target: "vodka",
        slots: ["SARC0000", "SARC0001"],
        allowOlder: true,
      }),
    );
  });

  test("a save that became older than the PS5 one is unchecked when the list changes", async () => {
    extras.gta6_export_preview = (args) =>
      Promise.resolve([
        makeRow("SARC0000", args.target === "victory" ? "Do Victory" : "Do VODKA", {
          status: args.target === "victory" ? "older_than_ps5" : "ready",
        }),
      ]);
    setupInvoke();

    render(PcToPs5);
    await screen.findByText("Do VODKA");
    expect((screen.getByRole("checkbox") as HTMLInputElement).checked).toBe(true);

    await fireEvent.click(screen.getByRole("radio", { name: /Victory/ }));
    await screen.findByText("Do Victory");
    expect((screen.getByRole("checkbox") as HTMLInputElement).checked).toBe(false);
  });

  test("reload also recovers from a failed start", async () => {
    let calls = 0;
    extras.gta6_status = () => (++calls === 1 ? Promise.reject("falhou") : Promise.resolve(statusMock));
    extras.gta6_export_preview = () => Promise.resolve([makeRow("SARC0000", "Alfa")]);
    setupInvoke();

    render(PcToPs5);
    await screen.findByRole("alert");
    await fireEvent.click(screen.getByRole("button", { name: "Atualizar lista" }));
    expect(await screen.findByText("Alfa")).toBeTruthy();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  test("missing on PS5 and damaged saves are disabled", async () => {
    extras.gta6_export_preview = () =>
      Promise.resolve([
        makeRow("SARC0000", "Alfa"),
        makeRow("SARC0001", "Beta", { status: "not_on_ps5", ps5_saved_at: null }),
        makeRow("SARC0002", "", { status: "damaged", saved_at: null, ps5_saved_at: null }),
      ]);
    setupInvoke();

    render(PcToPs5);
    await screen.findByText("Alfa");

    const missing = screen.getByRole("checkbox", { name: /Beta/ }) as HTMLInputElement;
    expect(missing.disabled).toBe(true);
    expect(missing.checked).toBe(false);
    expect(screen.getByText("Não existe no PS5")).toBeTruthy();
    expect(screen.getByText("Crie um save neste espaço no PS5 e exporte de novo.")).toBeTruthy();

    const damaged = screen.getByRole("checkbox", { name: /Danificado/ }) as HTMLInputElement;
    expect(damaged.disabled).toBe(true);
    expect(damaged.checked).toBe(false);
  });

  test("blocks generating while the key file is missing", async () => {
    statusMock.keys_ready = false;
    extras.gta6_export_preview = () => Promise.resolve([makeRow("SARC0000", "Alfa")]);
    setupInvoke();

    render(PcToPs5);
    expect(await screen.findByText(/gta6_save_tool\.py/)).toBeTruthy();
    expect(await screen.findByText("Escolha o arquivo de chaves para comparar os saves.")).toBeTruthy();
    expect(invoke).not.toHaveBeenCalledWith("gta6_export_preview", expect.anything());

    const btn = screen.getByRole("button", { name: "Gerar arquivos para o PS5" }) as HTMLButtonElement;
    expect(btn.disabled).toBe(true);
  });

  test("cancelling the export shows no message", async () => {
    extras.gta6_export_preview = () => Promise.resolve([makeRow("SARC0000", "Alfa")]);
    extras.gta6_export = () => Promise.resolve(null);
    setupInvoke();

    render(PcToPs5);
    await screen.findByText("Alfa");
    await fireEvent.click(screen.getByRole("button", { name: "Gerar arquivos para o PS5" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("gta6_export", expect.anything()));

    expect(screen.queryByRole("alert")).toBeNull();
    expect(screen.queryByRole("status")).toBeNull();
  });

  test("open program error is shown and Reload list fixes it", async () => {
    let calls = 0;
    extras.gta6_export_preview = () => {
      calls += 1;
      return calls === 1
        ? Promise.reject("Feche o jogo e tente de novo")
        : Promise.resolve([makeRow("SARC0000", "Alfa")]);
    };
    setupInvoke();

    render(PcToPs5);
    expect((await screen.findByRole("alert")).textContent).toContain("Feche o jogo");
    const btn = screen.getByRole("button", { name: "Gerar arquivos para o PS5" }) as HTMLButtonElement;
    expect(btn.disabled).toBe(true);

    await fireEvent.click(screen.getByRole("button", { name: "Atualizar lista" }));
    await screen.findByText("Alfa");
    expect(screen.queryByRole("alert")).toBeNull();
    await waitFor(() => expect(btn.disabled).toBe(false));
  });

  test("ignores a late answer after switching the target quickly", async () => {
    let resolveVictory!: (value: Gta6Inspection) => void;
    const slowVictory = new Promise<Gta6Inspection>((res) => {
      resolveVictory = res;
    });
    extras.gta6_inspect = (args) =>
      args.target === "victory" ? slowVictory : Promise.resolve(inspection);
    extras.gta6_export_preview = (args) =>
      Promise.resolve([
        makeRow("SARC0000", args.target === "victory" ? "Do Victory" : "Do VODKA"),
      ]);
    setupInvoke();

    render(PcToPs5);
    await screen.findByText("Do VODKA");

    await fireEvent.click(screen.getByRole("radio", { name: /Victory/ }));
    await fireEvent.click(screen.getByRole("radio", { name: /VODKA/ }));
    await screen.findByText("Do VODKA");

    resolveVictory(inspection);
    await new Promise((r) => setTimeout(r, 0));

    expect(screen.getByText("Do VODKA")).toBeTruthy();
    expect(screen.queryByText("Do Victory")).toBeNull();
  });

  test("switching the target with a failure blocks the button", async () => {
    extras.gta6_inspect = (args) =>
      args.target === "victory" ? Promise.reject("Formato desconhecido") : Promise.resolve(inspection);
    extras.gta6_export_preview = () => Promise.resolve([makeRow("SARC0000", "Alfa")]);
    setupInvoke();

    render(PcToPs5);
    await screen.findByText("Alfa");

    await fireEvent.click(screen.getByRole("radio", { name: /Victory/ }));
    expect((await screen.findByRole("alert")).textContent).toContain("Formato desconhecido");
    const btn = screen.getByRole("button", { name: "Gerar arquivos para o PS5" }) as HTMLButtonElement;
    expect(btn.disabled).toBe(true);
    expect(invoke).not.toHaveBeenCalledWith("gta6_export", expect.anything());
  });
});
