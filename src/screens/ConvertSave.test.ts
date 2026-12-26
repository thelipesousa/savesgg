import { fireEvent, render, screen } from "@testing-library/svelte";
import { expect, test, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (cmd: string) =>
    Promise.resolve(cmd === "gta6_status" ? { keys_ready: true, targets: [], conversions: [] } : null),
}));

import ConvertSave from "./ConvertSave.svelte";

test("starts from PS5 to PC and switches the panel with the direction", async () => {
  render(ConvertSave);
  expect(await screen.findByRole("heading", { name: "1. Save do PS5" })).toBeTruthy();

  const toPs5 = screen.getByRole("button", { name: "PC para PS5" });
  expect(toPs5.getAttribute("aria-pressed")).toBe("false");
  await fireEvent.click(toPs5);

  expect(toPs5.getAttribute("aria-pressed")).toBe("true");
  expect(await screen.findByRole("heading", { name: "2. Seu save do PS5" })).toBeTruthy();
  expect(screen.queryByRole("heading", { name: "1. Save do PS5" })).toBeNull();
});
