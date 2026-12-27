import { fireEvent, render, screen } from "@testing-library/svelte";
import { describe, expect, test, vi } from "vitest";
import DestinationPicker from "./DestinationPicker.svelte";
import type { Destination } from "../lib/types";

const dests: Destination[] = [
  {
    id: "sync:c:/users/ana/onedrive",
    label: "OneDrive",
    kind: { type: "synced_folder", provider: "one_drive" },
    root: "C:/Users/Ana/OneDrive/SavesGG Backups",
    available: true,
    free_bytes: null,
    has_backup: false,
  },
  {
    id: "disco:abcd1234",
    label: "PENDRIVE (E:)",
    kind: { type: "removable_drive" },
    root: "E:/",
    available: false,
    free_bytes: 1_000_000,
    has_backup: true,
  },
];

describe("DestinationPicker", () => {
  test("an unavailable destination is disabled", () => {
    render(DestinationPicker, { destinations: dests, preselected: [], onconfirm: vi.fn(), oncancel: vi.fn(), onaddfolder: vi.fn() });
    const pen = screen.getByRole("checkbox", { name: /PENDRIVE/ }) as HTMLInputElement;
    expect(pen.disabled).toBe(true);
  });

  test("nothing is checked and copying is disabled without automatic destinations", () => {
    render(DestinationPicker, { destinations: dests, preselected: [], onconfirm: vi.fn(), oncancel: vi.fn(), onaddfolder: vi.fn() });
    const boxes = screen.getAllByRole("checkbox") as HTMLInputElement[];
    expect(boxes.every((b) => !b.checked)).toBe(true);
    expect((screen.getByRole("button", { name: /Copiar/ }) as HTMLButtonElement).disabled).toBe(true);
  });

  test("checking a destination enables copying and sends the ids", async () => {
    const onconfirm = vi.fn();
    render(DestinationPicker, { destinations: dests, preselected: [], onconfirm, oncancel: vi.fn(), onaddfolder: vi.fn() });
    await fireEvent.click(screen.getByRole("checkbox", { name: /OneDrive/ }));
    const copy = screen.getByRole("button", { name: /Copiar/ }) as HTMLButtonElement;
    expect(copy.disabled).toBe(false);
    await fireEvent.click(copy);
    expect(onconfirm).toHaveBeenCalledWith(["sync:c:/users/ana/onedrive"]);
  });

  test("preselected destinations are checked", () => {
    render(DestinationPicker, { destinations: dests, preselected: ["sync:c:/users/ana/onedrive"], onconfirm: vi.fn(), oncancel: vi.fn(), onaddfolder: vi.fn() });
    expect((screen.getByRole("checkbox", { name: /OneDrive/ }) as HTMLInputElement).checked).toBe(true);
  });

  test("warns when the cloud app is closed", () => {
    const closed = [{ ...dests[0], client_running: false }, dests[1]];
    render(DestinationPicker, { destinations: closed, preselected: [], onconfirm: vi.fn(), oncancel: vi.fn(), onaddfolder: vi.fn() });
    expect(
      screen.getByText("O OneDrive não está aberto: os backups ficam na pasta, mas só sobem quando ele abrir."),
    ).toBeTruthy();
  });

  test("gives no warning when the cloud app is open", () => {
    const isOpen = [{ ...dests[0], client_running: true }, dests[1]];
    render(DestinationPicker, { destinations: isOpen, preselected: [], onconfirm: vi.fn(), oncancel: vi.fn(), onaddfolder: vi.fn() });
    expect(screen.queryByText(/não está aberto/)).toBeNull();
  });
});
