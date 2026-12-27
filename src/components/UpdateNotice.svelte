<script lang="ts">
  import type { Update } from "@tauri-apps/plugin-updater";
  import { installAndRestart } from "../lib/update";
  import { api } from "../lib/api";

  let { update }: { update: Update } = $props();

  let pct = $state<number | null>(null);
  let error = $state<string | null>(null);
  // Portable não tem instalador: a versão nova é baixada na página de downloads.
  let portable = $state(false);

  $effect(() => {
    api
      .isPortable()
      .then((p) => (portable = p === true))
      .catch(() => {});
  });

  async function download() {
    error = null;
    try {
      await api.openDownloadPage();
    } catch (e) {
      error = `Não deu para abrir a página: ${e instanceof Error ? e.message : String(e)}`;
    }
  }

  async function install() {
    error = null;
    pct = 0;
    try {
      await installAndRestart(update, (p) => (pct = p));
    } catch (e) {
      pct = null;
      error = `Não deu para atualizar: ${e instanceof Error ? e.message : String(e)}`;
    }
  }
</script>

<section class="card update-notice" role="status">
  <div>
    <strong>Versão {update.version} disponível</strong>
    {#if update.body}<p class="muted release-notes">{update.body}</p>{/if}
    {#if error}<p class="error">{error}</p>{/if}
  </div>
  {#if portable}
    <button type="button" class="primary-button" onclick={download}>Baixar a versão nova</button>
  {:else}
    <button type="button" class="primary-button" onclick={install} disabled={pct !== null}>
      {pct === null ? "Atualizar e reiniciar" : `Atualizando… ${pct}%`}
    </button>
  {/if}
</section>

<style>
  .update-notice {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    margin-bottom: 16px;
    border-color: var(--accent);
  }
  .release-notes {
    white-space: pre-line;
    margin: 4px 0 0;
  }
  .error {
    color: var(--danger);
  }
</style>
