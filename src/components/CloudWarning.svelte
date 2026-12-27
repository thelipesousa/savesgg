<script lang="ts">
  import type { Destination } from "../lib/types";

  // Aviso quando o app oficial da nuvem está fechado: os backups chegam à pasta, mas não sobem.
  let { destination }: { destination: Destination } = $props();
</script>

{#if destination.client_running === false}
  <span class="cloud-warning">
    O {destination.label} não está aberto: os backups ficam na pasta, mas só sobem quando ele abrir.
  </span>
{/if}

<style>
  .cloud-warning {
    display: block;
    color: var(--warning);
    font-size: 0.85em;
    margin-top: 2px;
  }
</style>
