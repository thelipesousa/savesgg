<script lang="ts">
  let {
    ready,
    busy,
    onpick,
    onforget,
  }: { ready: boolean; busy: boolean; onpick: () => void; onforget: () => void } = $props();
</script>

{#if ready}
  <div class="keys-row">
    <span class="muted">Chaves guardadas neste PC</span>
    <button type="button" class="botao-secundario compact-button" disabled={busy} onclick={onforget}>
      Esquecer
    </button>
  </div>
{:else}
  <div class="notice-box">
    <p>
      A conversão precisa do arquivo de chaves <span class="mono">gta6_save_tool.py</span>. O SavesGG não
      fornece esse arquivo, apenas lê e guarda as chaves neste PC.
    </p>
    <div class="acoes">
      <button type="button" class="botao-secundario" disabled={busy} onclick={onpick}>
        Escolher arquivo de chaves
      </button>
    </div>
  </div>
{/if}

<style>
  .keys-row {
    display: flex;
    align-items: center;
    gap: 12px;
    font-size: 0.9em;
  }
  .compact-button {
    padding: 4px 14px;
  }
  .notice-box {
    background: var(--superficie-2);
    border: 1px solid var(--aviso);
    border-radius: var(--raio-pequeno);
    padding: 12px 14px;
    display: grid;
    gap: 10px;
  }
  .notice-box .botao-secundario {
    background: var(--superficie);
  }
  .notice-box p {
    margin: 0;
  }
</style>
