<script lang="ts">
  import type { GameView } from "../lib/types";

  interface Props {
    game: GameView;
    /** "pequena" (lista), "grande" (grade/carrossel) */
    size?: "small" | "large";
  }

  let { game, size = "small" }: Props = $props();

  // Sem internet ou sem capa na Steam: cartão com a inicial (nunca ícone quebrado).
  // Guarda qual URL falhou, para a mesma capa voltar a tentar quando o jogo muda.
  let failedUrl = $state<string | null>(null);
  const url = $derived(game.cover_url && game.cover_url !== failedUrl ? game.cover_url : null);
  const initial = $derived(game.name.trim().charAt(0).toUpperCase() || "?");
  // Cor estável a partir do id.
  const hue = $derived([...game.id].reduce((h, c) => (h * 31 + c.charCodeAt(0)) % 360, 7));
</script>

<div class="cover {size}" style:background={`hsl(${hue} 45% 30%)`} aria-hidden="true">
  {#if url}
    <img src={url} alt="" loading="lazy" onerror={() => (failedUrl = url)} />
  {:else}
    <span>{initial}</span>
  {/if}
</div>

<style>
  .cover {
    display: grid;
    place-items: center;
    overflow: hidden;
    color: #fff;
    font-weight: 700;
    flex-shrink: 0;
  }
  .small {
    width: 56px;
    height: 56px;
    border-radius: var(--radius-small);
    font-size: 1.4em;
  }
  .large {
    width: 100%;
    aspect-ratio: 2 / 3;
    border-radius: var(--radius-small);
    font-size: 3em;
  }
  img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
</style>
