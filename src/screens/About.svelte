<script lang="ts">
  import Logo from "../components/Logo.svelte";
  import { api, errorMessage } from "../lib/api";
  import { checkForUpdate } from "../lib/update";
  import UpdateNotice from "../components/UpdateNotice.svelte";
  import type { Update } from "@tauri-apps/plugin-updater";

  let version = $state("");
  let error = $state<string | null>(null);

  let checking = $state(false);
  let upToDate = $state(false);
  let update = $state<Update | null>(null);
  let checkFailed = $state(false);

  async function check() {
    checking = true;
    upToDate = false;
    checkFailed = false;
    const r = await checkForUpdate();
    update = r.update;
    checkFailed = r.error !== null;
    upToDate = !checkFailed && update === null;
    checking = false;
  }

  async function openLogs() {
    error = null;
    try {
      await api.openLogsFolder();
    } catch (e) {
      error = errorMessage(e);
    }
  }
  $effect(() => {
    api.appVersion().then((v) => (version = v)).catch(() => {});
  });
</script>

<h1 class="about-title"><Logo size={36} /> Sobre o SavesGG</h1>
<div class="card about">
  <p>Versão {version}</p>
  <p>
    Encontra os saves dos seus jogos e faz backup para a nuvem, um pendrive ou um HD externo. Nenhum dado
    sai do seu PC, a não ser para os destinos que você escolher.
  </p>
  <p class="muted">
    Locais de saves baseados no <strong>ludusavi-manifest</strong> (licença MIT), com dados da
    <strong>PCGamingWiki</strong>. O conversor de saves do GTA 6 usa o que aprendemos com o
    <strong>gta6-save-to-anything</strong>, de Noamb15 (licença MIT). Obrigado a esses projetos.
  </p>
  <p class="muted">
    O SavesGG não é um produto oficial nem tem ligação com Rockstar Games, Take-Two, Sony ou Microsoft.
  </p>
  <div class="actions">
    <button type="button" class="secondary-button" onclick={check} disabled={checking}>
      {checking ? "Procurando…" : "Procurar atualização"}
    </button>
    <button type="button" class="secondary-button" onclick={openLogs}>Abrir pasta de logs</button>
  </div>
  {#if upToDate}<p class="muted" role="status">Você está na versão mais recente.</p>{/if}
  {#if checkFailed}
    <p class="muted" role="status">Não deu para procurar atualização agora (sem internet?). Tente mais tarde.</p>
  {/if}
  {#if update}<UpdateNotice update={update} />{/if}
  {#if error}<p class="error" role="alert">{error}</p>{/if}
</div>

<style>
  .about-title {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  h1 {
    margin-bottom: 16px;
  }
  .actions {
    display: flex;
    gap: 10px;
  }
  .about {
    display: grid;
    gap: 8px;
    max-width: 640px;
  }
  .error {
    color: var(--danger);
  }
</style>
