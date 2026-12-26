<script lang="ts">
  import PcToPs5 from "../components/convert/PcToPs5.svelte";
  import Ps5ToPc from "../components/convert/Ps5ToPc.svelte";

  type Direction = "to-pc" | "to-ps5";
  let direction = $state<Direction>("to-pc");

  const directions: { id: Direction; label: string; hint: string }[] = [
    { id: "to-pc", label: "PS5 para PC", hint: "Leve seu progresso do GTA 6 do PS5 para o PC." },
    { id: "to-ps5", label: "PC para PS5", hint: "Leve de volta ao PS5 o progresso que você fez no PC." },
  ];
  const hint = $derived(directions.find((d) => d.id === direction)?.hint);
</script>

<header>
  <h1>Converter save</h1>
  <div class="switch" role="group" aria-label="Direção da conversão">
    {#each directions as d (d.id)}
      <button type="button" aria-pressed={direction === d.id} onclick={() => (direction = d.id)}>
        {d.label}
      </button>
    {/each}
  </div>
  <p class="muted">{hint}</p>
</header>

{#if direction === "to-pc"}
  <Ps5ToPc />
{:else}
  <PcToPs5 />
{/if}

<style>
  header {
    display: grid;
    gap: 12px;
    justify-items: start;
    margin-bottom: 16px;
  }
  header p {
    margin: 0;
  }
  .switch {
    display: inline-flex;
    gap: 4px;
    padding: 4px;
    background: var(--superficie);
    border: 1px solid var(--borda);
    border-radius: 999px;
  }
  .switch button {
    background: none;
    border: 0;
    border-radius: 999px;
    padding: 6px 16px;
    color: var(--texto-suave);
  }
  .switch button:hover {
    color: var(--texto);
  }
  .switch button[aria-pressed="true"] {
    background: var(--destaque-fundo);
    color: var(--destaque);
  }
</style>
