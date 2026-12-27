// Atualização automática: procura a versão nova no repositório público de lançamentos,
// baixa, confere a assinatura (o plugin recusa arquivo sem assinatura válida) e reinicia.
import { check, type Update } from "@tauri-apps/plugin-updater";
import { relaunch } from "@tauri-apps/plugin-process";

/** Resultado da busca: a versão nova (ou `null` se está em dia) ou o erro. */
export interface UpdateCheck {
  update: Update | null;
  error: string | null;
}

/** Procura versão nova. Uma falha (sem internet, release ainda não publicada) vem em `error`. */
export async function checkForUpdate(): Promise<UpdateCheck> {
  try {
    return { update: await check(), error: null };
  } catch (e) {
    console.warn("não deu para procurar atualização", e);
    return { update: null, error: e instanceof Error ? e.message : String(e) };
  }
}

/** Baixa, instala e reinicia o app. `onProgress` recebe de 0 a 100. */
export async function installAndRestart(u: Update, onProgress: (pct: number) => void): Promise<void> {
  let total = 0;
  let downloaded = 0;
  await u.downloadAndInstall((ev) => {
    if (ev.event === "Started") total = ev.data.contentLength ?? 0;
    if (ev.event === "Progress") {
      downloaded += ev.data.chunkLength;
      if (total > 0) onProgress(Math.min(100, Math.round((downloaded / total) * 100)));
    }
    if (ev.event === "Finished") onProgress(100);
  });
  await relaunch();
}
