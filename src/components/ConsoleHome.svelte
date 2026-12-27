<script lang="ts">
  import type { GameView } from "../lib/types";
  import { formatBytes, formatRelative } from "../lib/format";
  import GameCover from "./GameCover.svelte";
  import PriorityBadge from "./PriorityBadge.svelte";

  interface Props {
    games: GameView[];
    /** Backup do jogo em destaque (abre o seletor de destino). */
    onbackup: (gameId: string) => void;
  }

  let { games, onbackup }: Props = $props();
  let index = $state(0);
  const current = $derived(games[Math.min(index, games.length - 1)]);

  let buttons = $state<HTMLButtonElement[]>([]);

  // Setas trocam o jogo em destaque e levam o foco junto (navegação de console).
  function onArrowKey(e: KeyboardEvent) {
    if (e.key === "ArrowRight") index = Math.min(index + 1, games.length - 1);
    else if (e.key === "ArrowLeft") index = Math.max(index - 1, 0);
    else return;
    e.preventDefault();
    buttons[index]?.focus();
  }
</script>

{#if current}
  <section class="featured card">
    <div class="featured-cover"><GameCover game={current} size="large" /></div>
    <div class="info">
      <PriorityBadge priority={current.priority} />
      <h2>{current.name}</h2>
      <p class="muted">
        {current.files} {current.files === 1 ? "arquivo" : "arquivos"} · {formatBytes(current.total_bytes)} ·
        último backup {formatRelative(current.last_backup)}
      </p>
      <button type="button" class="primary-button" onclick={() => onbackup(current.id)}>Fazer backup agora</button>
    </div>
  </section>

  <ul class="carousel" aria-label="Biblioteca">
    {#each games as g, i (g.id)}
      <li class:active={i === index}>
        <button type="button" aria-label={g.name} aria-current={i === index ? "true" : undefined}
          bind:this={buttons[i]} onclick={() => (index = i)} onkeydown={onArrowKey}>
          <GameCover game={g} size="large" />
          <span class="name">{g.name}</span>
        </button>
      </li>
    {/each}
  </ul>
{/if}

<style>
  .featured {
    display: grid;
    grid-template-columns: 160px 1fr;
    gap: 24px;
    align-items: center;
    background: var(--banner);
    margin-top: 16px;
  }
  .info {
    display: grid;
    gap: 10px;
    justify-items: start;
  }
  .info h2 {
    font-size: 2em;
  }
  .carousel {
    display: flex;
    gap: 12px;
    overflow-x: auto;
    padding: 12px 2px;
    margin: 12px 0 20px;
    list-style: none;
    scroll-snap-type: x mandatory;
  }
  .carousel li {
    flex: 0 0 120px;
    scroll-snap-align: start;
  }
  .carousel button {
    width: 100%;
    display: grid;
    gap: 6px;
    background: none;
    border: 2px solid transparent;
    border-radius: var(--radius-small);
    padding: 4px;
    color: var(--text);
  }
  .carousel li.active button {
    border-color: var(--accent);
    box-shadow: var(--glow);
  }
  .name {
    font-size: 0.8em;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
</style>
