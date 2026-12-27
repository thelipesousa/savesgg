import { readFileSync } from "node:fs";
import { describe, expect, test } from "vitest";

// Mede o contraste (WCAG) dos pares de cor de cada tema direto do CSS.
const css = readFileSync("src/theme/themes.css", "utf-8");

function vars(theme: string): Record<string, string> {
  const block = css.split(`[data-theme="${theme}"] {`)[1].split("}")[0];
  return Object.fromEntries([...block.matchAll(/--([\w-]+):\s*([^;]+);/g)].map((m) => [m[1], m[2].trim()]));
}

type RGBA = [number, number, number, number];
function color(v: string): RGBA {
  const h = v.match(/^#([0-9a-f]{6})$/i);
  if (h) return [0, 2, 4].map((i) => parseInt(h[1].slice(i, i + 2), 16)).concat(1) as RGBA;
  const r = v.match(/rgb\((\d+) (\d+) (\d+)(?: \/ ([\d.]+))?\)/);
  if (r) return [+r[1], +r[2], +r[3], r[4] ? +r[4] : 1];
  throw new Error(`cor não reconhecida: ${v}`);
}
function blend(c: RGBA, background: RGBA): RGBA {
  const a = c[3];
  return [0, 1, 2].map((i) => c[i] * a + background[i] * (1 - a)).concat(1) as RGBA;
}
function lum(c: RGBA): number {
  const l = c.slice(0, 3).map((v) => {
    const s = v / 255;
    return s <= 0.03928 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * l[0] + 0.7152 * l[1] + 0.0722 * l[2];
}
function contrast(text: string, background: string, base: string): number {
  const b = color(base);
  const f = blend(color(background), b);
  const t = blend(color(text), f);
  const [l1, l2] = [lum(t), lum(f)].sort((a, c) => c - a);
  return (l1 + 0.05) / (l2 + 0.05);
}

const PAIRS: [string, string, string][] = [
  ["danger", "danger-bg", "selo de prioridade alta"],
  ["warning", "warning-bg", "selo de prioridade média"],
  ["ok", "ok-bg", "selo de prioridade baixa"],
  ["accent-text", "accent", "texto do botão principal"],
  ["accent", "accent-bg", "item ativo do menu"],
  ["text-muted", "surface", "texto secundário"],
  ["text-muted", "surface-2", "texto secundário em cartão"],
  ["text", "bg", "texto principal"],
  ["brand", "surface", "\"GG\" do nome no menu"],
];

describe.each(["gamer", "pastel", "win11", "cyberpunk", "console"])("theme %s", (theme) => {
  const v = vars(theme);
  test.each(PAIRS)("%s on %s (%s) has a contrast of at least 4.5:1", (t, f) => {
    const r = contrast(v[t], v[f], v.surface);
    expect(r, `${theme}: --${t} sobre --${f} = ${r.toFixed(2)}`).toBeGreaterThanOrEqual(4.5);
  });
});
