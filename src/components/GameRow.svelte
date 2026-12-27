<script lang="ts">
  import type { GameView, Store } from "../lib/types";
  import { formatBytes, formatRelative } from "../lib/format";
  import PriorityBadge from "./PriorityBadge.svelte";
  import GameCover from "./GameCover.svelte";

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


  const storeNames: Record<Store, string> = {
    steam: "Steam",
    epic: "Epic",
    gog: "GOG",
    xbox: "Xbox",
    emulador: "Emulador",
    sem_loja: "Sem loja",
  };

  const pending = $derived(game.source === "heuristic" && !game.confirmed);
</script>

<li class="game-row card" class:selected={selected}>
  <label class="selection">
    <input type="checkbox" checked={selected} onchange={ontoggle} aria-label={`Selecionar ${game.name}`} />
  </label>
  <GameCover {game} />
  <div class="info">
    <div class="title">
      <h3>{game.name}</h3>
      <span class="chip">{storeNames[game.store]}</span>
      {#if pending}<span class="chip warning">Possível save — confirmar</span>{/if}
      {#if game.store === "xbox"}<span class="chip">backup bruto</span>{/if}
    </div>
    <div class="badges">
      <PriorityBadge priority={game.priority} />
      {#if game.protections.length === 0}
        <span class="chip no-copy">Sem cópia fora do PC</span>
      {/if}
      {#each game.protections as p (p)}
        <span class="chip" class:ok={p !== "Nuvem não confirmada"} class:warning={p === "Nuvem não confirmada"}>{p}</span>
      {/each}
    </div>
    <div class="save-path mono muted" title={game.save_roots.join("\n")}>{game.save_roots[0] ?? ""}</div>
  </div>
  <div class="numbers">
    <span>{game.files} {game.files === 1 ? "arquivo" : "arquivos"} · {formatBytes(game.total_bytes)}</span>
    {#if game.last_played}<span class="muted">Jogado {formatRelative(game.last_played)}</span>{/if}
    <span class="muted">Último backup: {formatRelative(game.last_backup)}</span>
    {#if game.source === "manual" && onremove}
      <button type="button" class="secondary-button remove" onclick={remove}>Remover</button>
    {/if}
    {#if pending && onconfirm}
      <span class="confirm-actions">
        <button type="button" class="secondary-button" onclick={() => onconfirm(true)}>Confirmar</button>
        <button type="button" class="danger-button" onclick={() => onconfirm(false)}>Descartar</button>
      </span>
    {/if}
  </div>
</li>

<style>
  .game-row {
    display: grid;
    grid-template-columns: auto 56px 1fr auto;
    gap: 16px;
    align-items: center;
    padding: 14px 18px;
    list-style: none;
  }
  .selected {
    border-color: var(--accent);
  }
  .title {
    display: flex;
    gap: 8px;
    align-items: center;
    flex-wrap: wrap;
  }
  .title h3 {
    font-size: 1.05em;
  }
  .badges {
    display: flex;
    gap: 6px;
    margin: 6px 0;
    flex-wrap: wrap;
  }
  .save-path {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    max-width: 52ch;
  }
  .numbers {
    display: grid;
    justify-items: end;
    gap: 4px;
    font-size: 0.9em;
  }
  .confirm-actions {
    display: flex;
    gap: 6px;
    margin-top: 4px;
  }
  .remove {
    padding: 4px 12px;
  }
  .confirm-actions button {
    padding: 4px 12px;
  }
  .chip.warning {
    color: var(--warning);
    border-color: var(--warning);
  }
  .chip.no-copy {
    color: var(--danger);
    border-color: var(--danger);
  }
</style>
