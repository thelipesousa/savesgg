<script lang="ts">
  import { api, errorMessage } from "../lib/api";
  import type { Destination } from "../lib/types";

  interface Props {
    drive: Destination;
    onclose: () => void;
  }

  let { drive, onclose }: Props = $props();
  let copying = $state(false);
  let result = $state<string | null>(null);

  async function copy() {
    copying = true;
    try {
      const r = await api.copyAllTo(drive.id);
      const errors = r.filter((x) => x.status === "error").length;
      const created = r.filter((x) => x.status === "created").length;
      result =
        errors > 0
          ? `${created} copiados, ${errors} com problema (o jogo está aberto?).`
          : `Pronto: ${created} ${created === 1 ? "versão copiada" : "versões copiadas"}.`;
    } catch (e) {
      result = errorMessage(e);
    } finally {
      copying = false;
    }
  }
</script>

<div class="card drive-notice" role="status">
  <span class="icon" aria-hidden="true">💾</span>
  <div class="text">
    <strong>{drive.label} conectado.</strong>
    {#if result}
      <span>{result}</span>
    {:else if drive.has_backup}
      <span class="muted">Ele já tem um backup do SavesGG. Atualizar com os saves de agora?</span>
    {:else}
      <span class="muted">Copiar todos os saves para ele?</span>
    {/if}
  </div>
  {#if !result}
    <button type="button" class="primary-button" onclick={copy} disabled={copying}>
      {copying ? "Copiando…" : drive.has_backup ? "Atualizar backup" : "Copiar"}
    </button>
    <button type="button" class="secondary-button" onclick={onclose} disabled={copying}>Agora não</button>
  {:else}
    <button type="button" class="secondary-button" onclick={onclose}>Fechar</button>
  {/if}
</div>

<style>
  .drive-notice {
    display: flex;
    align-items: center;
    gap: 14px;
    margin-top: 16px;
    border-color: rgb(77 159 255 / 0.5);
  }
  .icon {
    font-size: 1.6em;
  }
  .text {
    display: grid;
    gap: 2px;
    flex: 1;
  }
</style>
