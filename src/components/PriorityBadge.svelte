<script lang="ts">
  import type { Priority } from "../lib/types";

  let { priority }: { priority: Priority } = $props();

  const text: Record<Priority, string> = {
    high: "Prioridade alta",
    medium: "Prioridade média",
    low: "Prioridade baixa",
  };
</script>

<span class="badge {priority}">{text[priority]}</span>

<style>
  .badge {
    display: inline-block;
    border-radius: 6px;
    padding: 2px 10px;
    font-size: 0.8em;
    font-weight: 600;
  }
  .high {
    background: var(--danger-bg);
    color: var(--danger);
  }
  .medium {
    background: var(--warning-bg);
    color: var(--warning);
  }
  .low {
    background: var(--ok-bg);
    color: var(--ok);
  }
</style>
