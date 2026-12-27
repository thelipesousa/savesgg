export interface Theme {
  id: string;
  name: string;
  description: string;
  /** fundo, superfície, destaque (amostra no seletor) */
  swatch: [string, string, string];
}

export const THEMES: Theme[] = [
  { id: "gamer", name: "Gamer", description: "Escuro com verde neon", swatch: ["#0b100e", "#131a17", "#19e6a0"] },
  { id: "pastel", name: "Pastel", description: "Claro e fofinho", swatch: ["#f4effc", "#ffffff", "#6d55d9"] },
  { id: "win11", name: "Windows 11", description: "Claro e limpo", swatch: ["#f3f3f3", "#ffffff", "#0067c0"] },
  { id: "cyberpunk", name: "Cyberpunk", description: "Neon ciano e rosa", swatch: ["#07090e", "#0c1220", "#00f0ff"] },
  { id: "console", name: "Console", description: "Capas em destaque", swatch: ["#10131a", "#1d2026", "#dbb8ff"] },
];

/** Aplica o tema no `<html>`; id desconhecido vira o padrão. Devolve o id aplicado. */
export function applyTheme(id: string): string {
  const theme = THEMES.find((t) => t.id === id)?.id ?? THEMES[0].id;
  document.documentElement.dataset.theme = theme;
  return theme;
}
