<script lang="ts">
  import { api, errorMessage } from "../lib/api";
  import type { GameView } from "../lib/types";

  interface Props {
    /** Recebe a lista de jogos já com o novo. */
    onadded: (games: GameView[]) => void;
    onclose: () => void;
  }
  let { onadded, onclose }: Props = $props();

  let name = $state("");
  let error = $state<string | null>(null);
  let saving = $state(false);

  async function addGame() {
    if (saving || name.trim() === "") return;
    error = null;
    saving = true;
    try {
      const list = await api.addManualGame(name);
      if (list) onadded(list);
    } catch (err) {
      error = errorMessage(err);
    } finally {
      saving = false;
    }
  }
</script>

<form
  class="card add-game"
  onsubmit={(e) => {
    e.preventDefault();
    addGame();
  }}
>
  <h2>Adicionar jogo</h2>
  <p class="muted">Para jogos que o SavesGG não achou sozinho. Depois do nome, escolha a pasta dos saves e, se quiser, o .exe.</p>
  <label>
    Nome do jogo
    <input type="text" maxlength="80" bind:value={name} required />
  </label>
  {#if error}<p class="error" role="alert">{error}</p>{/if}
  <div class="actions">
    <button type="button" class="secondary-button" onclick={onclose}>Cancelar</button>
    <button type="button" class="primary-button" disabled={saving || name.trim() === ""} onclick={addGame}>
      Escolher pasta do save e adicionar
    </button>
  </div>
</form>

<style>
  .add-game {
    display: grid;
    gap: 10px;
    margin-bottom: 16px;
  }
  label {
    display: grid;
    gap: 4px;
  }
  .actions {
    display: flex;
    gap: 10px;
    justify-content: flex-end;
  }
  .error {
    color: var(--danger);
  }
</style>
