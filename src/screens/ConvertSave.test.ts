import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { beforeEach, describe, expect, test, vi } from "vitest";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...a: unknown[]) => invoke(...a) }));

import ConvertSave from "./ConvertSave.svelte";
import type {
  Gta6Inspection,
  Gta6SaveView,
  Gta6Status,
  Gta6Target,
  Gta6UndoPreview,
} from "../lib/types";

function makeSave(slot: string, extra: Partial<Gta6SaveView> = {}): Gta6SaveView {
  return {
    slot,
    title: `Missão ${slot}`,
    saved_at: "2026-12-20T18:30:00Z",
    autosave: false,
    replaces: false,
    damaged: false,
    ...extra,
  };
}

let statusMock: Gta6Status;
const extras: Record<string, (args: Record<string, unknown>) => unknown> = {};

function setupInvoke() {
  invoke.mockImplementation((cmd: string, args: Record<string, unknown> = {}) => {
    if (extras[cmd]) return extras[cmd](args);
    if (cmd === "gta6_status") return Promise.resolve(statusMock);
    return Promise.resolve(null);
  });
}

beforeEach(() => {
  invoke.mockReset();
  for (const k of Object.keys(extras)) delete extras[k];
  statusMock = {
    keys_ready: true,
    targets: [
      { target: "vodka", folder: "C:/Games/VODKA/Saves" },
      { target: "victory", folder: null },
    ],
    conversions: [],
  };
});

describe("ConvertSave", () => {
  test("converts saves to VODKA without replacing any", async () => {
    const inspection: Gta6Inspection = {
      source_name: "ps5_gta6.zip",
      saves: [
        makeSave("SARC0000", { title: "Prólogo", autosave: true }),
        makeSave("SARC0001", { title: "Vice Beach" }),
      ],
      notes: ["Todos os saves estão prontos."],
    };
    extras.gta6_pick_source = () => Promise.resolve(inspection);
    extras.gta6_inspect = () => Promise.resolve(inspection);
    extras.gta6_convert = () =>
      Promise.resolve({ converted: ["SARC0000", "SARC0001"], zip_name: null });
    setupInvoke();

    render(ConvertSave);
    await screen.findByText("Chaves guardadas neste PC");

    await fireEvent.click(screen.getByRole("button", { name: "Escolher zip" }));
    expect(await screen.findByText("ps5_gta6.zip")).toBeTruthy();
    expect(screen.getByText("Automático")).toBeTruthy();
    expect(screen.getByText("Todos os saves estão prontos.")).toBeTruthy();

    const convertBtn = screen.getByRole("button", { name: "Converter 2 saves" });
    await fireEvent.click(convertBtn);

    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("gta6_convert", {
        target: "vodka",
        slots: ["SARC0000", "SARC0001"],
      }),
    );
    expect(screen.queryByRole("dialog")).toBeNull();
    expect((await screen.findByRole("status")).textContent).toContain(
      "2 saves convertidos. Abra o jogo no VODKA e carregue o save.",
    );
  });

  test("asks before replacing a save in VODKA", async () => {
    const inspection: Gta6Inspection = {
      source_name: "ps5_gta6.zip",
      saves: [makeSave("SARC0000", { title: "Capítulo 2", replaces: true })],
      notes: [],
    };
    extras.gta6_pick_source = () => Promise.resolve(inspection);
    extras.gta6_inspect = () => Promise.resolve(inspection);
    extras.gta6_convert = () => Promise.resolve({ converted: ["SARC0000"], zip_name: null });
    setupInvoke();

    render(ConvertSave);
    await screen.findByText("Chaves guardadas neste PC");
    await fireEvent.click(screen.getByRole("button", { name: "Escolher zip" }));
    expect(await screen.findByText("Substitui um save do PC")).toBeTruthy();

    await fireEvent.click(screen.getByRole("button", { name: "Converter 1 save" }));

    const dialog = await screen.findByRole("dialog");
    expect(dialog.textContent).toContain("Uma cópia é guardada antes");
    const cancelBtn = screen.getByRole("button", { name: "Cancelar" });
    expect(document.activeElement).toBe(cancelBtn);

    // Escape fecha sem converter.
    await fireEvent.keyDown(window, { key: "Escape" });
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(invoke).not.toHaveBeenCalledWith("gta6_convert", expect.anything());

    // Confirmar chama a conversão.
    await fireEvent.click(screen.getByRole("button", { name: "Converter 1 save" }));
    await screen.findByRole("dialog");
    await fireEvent.click(screen.getByRole("button", { name: "Substituir e converter" }));

    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("gta6_convert", {
        target: "vodka",
        slots: ["SARC0000"],
      }),
    );
    expect((await screen.findByRole("status")).textContent).toContain(
      "1 save convertido. Abra o jogo no VODKA e carregue o save.",
    );
  });

  test("damaged save is unchecked and disabled", async () => {
    const inspection: Gta6Inspection = {
      source_name: "ps5_gta6.zip",
      saves: [
        makeSave("SARC0000", { title: "Bom" }),
        makeSave("SARC0001", { title: "Quebrado", damaged: true }),
      ],
      notes: [],
    };
    extras.gta6_pick_source = () => Promise.resolve(inspection);
    extras.gta6_convert = () => Promise.resolve({ converted: ["SARC0000"], zip_name: null });
    setupInvoke();

    render(ConvertSave);
    await screen.findByText("Chaves guardadas neste PC");
    await fireEvent.click(screen.getByRole("button", { name: "Escolher zip" }));

    const goodBox = (await screen.findByRole("checkbox", { name: /Bom/ })) as HTMLInputElement;
    const badBox = screen.getByRole("checkbox", { name: /Quebrado/ }) as HTMLInputElement;
    expect(goodBox.checked).toBe(true);
    expect(badBox.checked).toBe(false);
    expect(badBox.disabled).toBe(true);
    expect(screen.getByText("Danificado")).toBeTruthy();

    await fireEvent.click(screen.getByRole("button", { name: "Converter 1 save" }));
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("gta6_convert", {
        target: "vodka",
        slots: ["SARC0000"],
      }),
    );
  });

  test("blocks the conversion until the key file is picked", async () => {
    statusMock.keys_ready = false;
    const inspection: Gta6Inspection = {
      source_name: "ps5_gta6.zip",
      saves: [makeSave("SARC0000", { title: "Início" })],
      notes: [],
    };
    extras.gta6_pick_source = () => Promise.resolve(inspection);
    extras.gta6_pick_keys = () => {
      statusMock = { ...statusMock, keys_ready: true };
      return Promise.resolve(true);
    };
    extras.gta6_inspect = () => Promise.resolve(inspection);
    setupInvoke();

    render(ConvertSave);
    expect(await screen.findByText(/gta6_save_tool\.py/)).toBeTruthy();

    await fireEvent.click(screen.getByRole("button", { name: "Escolher zip" }));
    await screen.findByText("Início");

    const convertBtn = screen.getByRole("button", { name: "Converter 1 save" }) as HTMLButtonElement;
    expect(convertBtn.disabled).toBe(true);

    await fireEvent.click(screen.getByRole("button", { name: "Escolher arquivo de chaves" }));
    await screen.findByText("Chaves guardadas neste PC");
    expect(invoke).toHaveBeenCalledWith("gta6_inspect", { target: "vodka" });
    await waitFor(() => expect(convertBtn.disabled).toBe(false));
  });

  test("cancelling the pickers shows no error", async () => {
    extras.gta6_pick_source = () => Promise.resolve(null);
    extras.gta6_pick_target_folder = () => Promise.resolve(null);
    setupInvoke();

    render(ConvertSave);
    await screen.findByText("Chaves guardadas neste PC");

    await fireEvent.click(screen.getByRole("button", { name: "Escolher zip" }));
    await fireEvent.click(screen.getByRole("button", { name: "Escolher pasta" }));
    await fireEvent.click(screen.getByRole("button", { name: "Escolher pasta do VODKA" }));

    expect(screen.queryByRole("alert")).toBeNull();
  });

  test("Victory converts without a folder and shows the zip name", async () => {
    const inspection: Gta6Inspection = {
      source_name: "ps5_gta6.zip",
      saves: [makeSave("SARC0000", { title: "Final" })],
      notes: [],
    };
    extras.gta6_pick_source = () => Promise.resolve(inspection);
    extras.gta6_convert = () =>
      Promise.resolve({ converted: ["SARC0000"], zip_name: "gta6_victory.zip" });
    setupInvoke();

    render(ConvertSave);
    await screen.findByText("Chaves guardadas neste PC");

    await fireEvent.click(screen.getByRole("radio", { name: /Victory/ }));
    expect(screen.getByText("Pasta não encontrada")).toBeTruthy();

    await fireEvent.click(screen.getByRole("button", { name: "Escolher zip" }));
    await screen.findByText("Final");

    await fireEvent.click(screen.getByRole("button", { name: "Converter 1 save" }));
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("gta6_convert", {
        target: "victory",
        slots: ["SARC0000"],
      }),
    );
    expect((await screen.findByRole("status")).textContent).toContain(
      "Zip gta6_victory.zip criado. No jogo, aperte F1 e escolha IMPORT SAVE.",
    );
  });

  test("undo warns about new progress and runs when confirmed", async () => {
    statusMock.conversions = [
      {
        id: "conv-1",
        created_at: "2026-12-21T14:00:00Z",
        target: "vodka",
        slots: ["SARC0000", "SARC0001"],
      },
    ];
    const preview: Gta6UndoPreview = {
      changed: ["SARC0000"],
      removed: ["SARC0001"],
    };
    extras.gta6_undo_preview = () => Promise.resolve(preview);
    extras.gta6_undo = () => {
      statusMock = { ...statusMock, conversions: [] };
      return Promise.resolve(null);
    };
    setupInvoke();

    render(ConvertSave);
    expect(await screen.findByText("Conversões feitas")).toBeTruthy();

    await fireEvent.click(screen.getByRole("button", { name: "Desfazer" }));
    const dialog = await screen.findByRole("dialog");
    expect(dialog.textContent).toContain("SARC0000");
    // O texto quebra de linha no arquivo da tela: compara com espaços simples.
    expect(dialog.textContent?.replace(/\s+/g, " ")).toContain("progresso novo sai do jogo");
    expect(dialog.textContent).toContain("SARC0001");
    expect(document.activeElement).toBe(screen.getByRole("button", { name: "Cancelar" }));

    await fireEvent.click(screen.getByRole("button", { name: "Desfazer conversão" }));
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("gta6_undo", { id: "conv-1" }));
    await waitFor(() => expect(screen.queryByText("Conversões feitas")).toBeNull());
  });

  test("command error is shown as an alert", async () => {
    extras.gta6_pick_source = () => Promise.reject("Zip ainda criptografado");
    setupInvoke();

    render(ConvertSave);
    await screen.findByText("Chaves guardadas neste PC");

    await fireEvent.click(screen.getByRole("button", { name: "Escolher zip" }));
    expect((await screen.findByRole("alert")).textContent).toContain("Zip ainda criptografado");
  });

  test("does not convert with the list of another target when the check fails", async () => {
    const inspection: Gta6Inspection = {
      source_name: "ps5_gta6.zip",
      saves: [makeSave("SARC0000", { title: "Final" })],
      notes: [],
    };
    extras.gta6_pick_source = () => Promise.resolve(inspection);
    extras.gta6_inspect = () => Promise.reject("Formato desconhecido");
    setupInvoke();

    render(ConvertSave);
    await screen.findByText("Chaves guardadas neste PC");
    await fireEvent.click(screen.getByRole("button", { name: "Escolher zip" }));
    await screen.findByText("Final");

    await fireEvent.click(screen.getByRole("radio", { name: /Victory/ }));
    expect((await screen.findByRole("alert")).textContent).toContain("Formato desconhecido");
    const btn = screen.getByRole("button", { name: "Converter 1 save" }) as HTMLButtonElement;
    expect(btn.disabled).toBe(true);
  });

  test("ignores a late answer after switching the target quickly", async () => {
    const initial: Gta6Inspection = {
      source_name: "ps5_gta6.zip",
      saves: [makeSave("SARC0000", { title: "Inicial", replaces: false })],
      notes: [],
    };
    let resolveVictory!: (value: Gta6Inspection) => void;
    const victoryPromise = new Promise<Gta6Inspection>((res) => {
      resolveVictory = res;
    });

    extras.gta6_pick_source = () => Promise.resolve(initial);
    extras.gta6_inspect = (args: Record<string, unknown>) => {
      const target = args.target as Gta6Target;
      if (target === "victory") return victoryPromise;
      return Promise.resolve({
        source_name: "ps5_gta6.zip",
        saves: [makeSave("SARC0000", { title: "Atualizado VODKA", replaces: true })],
        notes: [],
      });
    };
    setupInvoke();

    render(ConvertSave);
    await screen.findByText("Chaves guardadas neste PC");
    await fireEvent.click(screen.getByRole("button", { name: "Escolher zip" }));
    await screen.findByText("Inicial");

    // Troca para Victory (lento) e volta logo para VODKA (rápido).
    await fireEvent.click(screen.getByRole("radio", { name: /Victory/ }));
    await fireEvent.click(screen.getByRole("radio", { name: /VODKA/ }));
    expect(await screen.findByText("Atualizado VODKA")).toBeTruthy();

    // A resposta velha do Victory chega depois e deve ser ignorada.
    resolveVictory({
      source_name: "ps5_gta6.zip",
      saves: [makeSave("SARC0000", { title: "Velho Victory", replaces: false })],
      notes: [],
    });
    await Promise.resolve();
    await Promise.resolve();

    expect(screen.getByText("Atualizado VODKA")).toBeTruthy();
    expect(screen.queryByText("Velho Victory")).toBeNull();
  });
});
