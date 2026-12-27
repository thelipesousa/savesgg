<script lang="ts">
  import CloudWarning from "./CloudWarning.svelte";
  import type { Destination } from "../lib/types";
  import { formatBytes } from "../lib/format";

  interface Props {
    destinations: Destination[];
    preselected: string[];
    onconfirm: (ids: string[]) => void;
    oncancel: () => void;
    onaddfolder: () => void;
  }

  let { destinations, preselected, onconfirm, oncancel, onaddfolder }: Props = $props();

  let selected = $state<string[]>([]);
  $effect.pre(() => {
    selected = preselected.filter((id) => destinations.some((d) => d.id === id && d.available));
  });

  function toggle(id: string) {
    selected = selected.includes(id) ? selected.filter((s) => s !== id) : [...selected, id];
  }

  function icon(d: Destination): string {
    if (d.kind.type === "synced_folder" || d.kind.type === "cloud") return "☁️";
    if (d.kind.type === "removable_drive") return "💾";
    return "📁";
  }
</script>

<div class="modal-backdrop" role="presentation" onclick={oncancel}>
  <div
    class="modal"
    role="dialog"
    aria-modal="true"
    aria-labelledby="destination-title"
    tabindex="-1"
    onclick={(e) => e.stopPropagation()}
    onkeydown={(e) => e.key === "Escape" && oncancel()}
  >
    <h2 id="destination-title">Para onde mandar os saves?</h2>
    {#if destinations.length === 0}
      <p class="muted">Nenhum destino encontrado. Adicione uma pasta ou plugue um pendrive.</p>
    {/if}
    <ul class="destination-list">
      {#each destinations as d (d.id)}
        <li class:unavailable={!d.available}>
          <label>
            <input
              type="checkbox"
              checked={selected.includes(d.id)}
              disabled={!d.available}
              onchange={() => toggle(d.id)}
              aria-label={d.label}
            />
            <span class="icon" aria-hidden="true">{icon(d)}</span>
            <span class="name">{d.label}</span>
            <span class="details">
              {#if !d.available}indisponível{/if}
              {#if d.free_bytes !== null}{formatBytes(d.free_bytes)} livres{/if}
              {#if d.has_backup}<span class="chip">já tem backup</span>{/if}
            </span>
          </label>
          <CloudWarning destination={d} />
        </li>
      {/each}
    </ul>
    <div class="actions">
      <button type="button" class="secondary-button" onclick={onaddfolder}>Adicionar pasta…</button>
      <span class="spacer"></span>
      <button type="button" class="secondary-button" onclick={oncancel}>Cancelar</button>
      <button
        type="button"
        class="primary-button"
        disabled={selected.length === 0}
        onclick={() => onconfirm(selected)}
      >
        Copiar
      </button>
    </div>
  </div>
</div>
