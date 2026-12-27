import { describe, expect, test } from "vitest";
import { THEMES, applyTheme } from "./theme";

describe("themes", () => {
  test("the 5 themes in the app order", () => {
    expect(THEMES.map((t) => t.id)).toEqual(["gamer", "pastel", "win11", "cyberpunk", "console"]);
  });

  test("applying a theme marks the html", () => {
    applyTheme("pastel");
    expect(document.documentElement.dataset.theme).toBe("pastel");
    applyTheme("azul");
    expect(document.documentElement.dataset.theme).toBe("gamer");
  });
});
