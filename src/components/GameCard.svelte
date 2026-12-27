<script lang="ts">
  import type { GameView } from "../lib/types";
  import { formatRelative } from "../lib/format";
  import GameCover from "./GameCover.svelte";
  import PriorityBadge from "./PriorityBadge.svelte";

  interface Props {
    game: GameView;
    selected: boolean;
    ontoggle: () => void;
    onconfirm?: (keep: boolean) => void;
    /** Só para jogos adicionados à mão. */
    onremove?: () => void;
  }

  let { game, selected, ontoggle, onconfirm, onremove }: Props = $props();
  function remove() {
    if (onremove && confirm(`Remover ${game.name} da lista? Os backups continuam guardados.`)) onremove();
  }

  const pending = $derived(game.source === "heuristic" && !game.confirmed);
</script>

<li class="game-card" class:selected={selected}>
  <label class="selection">
    <input type="checkbox" checked={selected} onchange={ontoggle} aria-label={`Selecionar ${game.name}`} />
  </label>
  <GameCover {game} size="large" />
  <h3 title={game.name}>{game.name}</h3>
  <PriorityBadge priority={game.priority} />
  {#if pending}
    <span class="chip warning">Possível save — confirmar</span>
    {#if onconfirm}
      <span class="confirm-actions">
        <button type="button" class="secondary-button" onclick={() => onconfirm(true)}>Confirmar</button>
        <button type="button" class="danger-button" onclick={() => onconfirm(false)}>Descartar</button>
      </span>
    {/if}
  {/if}
  {#if game.last_played}<span class="muted small-text">Jogado {formatRelative(game.last_played)}</span>{/if}
  <span class="muted small-text">Último backup: {formatRelative(game.last_backup)}</span>
  {#if game.source === "manual" && onremove}
    <button type="button" class="secondary-button" onclick={remove}>Remover</button>
  {/if}
</li>

<style>
  .game-card {
    list-style: none;
    position: relative;
    display: grid;
    gap: 6px;
    padding: 10px;
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }
  .selected {
    border-color: var(--accent);
    box-shadow: var(--glow);
  }
  .selection {
    position: absolute;
    top: 16px;
    left: 16px;
    z-index: 1;
  }
  h3 {
    font-size: 0.95em;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .small-text {
    font-size: 0.8em;
  }
  .chip.warning {
    color: var(--warning);
    border-color: var(--warning);
    justify-self: start;
  }
  .confirm-actions {
    display: flex;
    gap: 6px;
  }
  .confirm-actions button {
    padding: 4px 10px;
    font-size: 0.85em;
  }
</style>
