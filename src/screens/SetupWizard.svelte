<script lang="ts">
  import CloudAccounts from "../components/CloudAccounts.svelte";
  import CloudWarning from "../components/CloudWarning.svelte";
  import Logo from "../components/Logo.svelte";
  import { api, errorMessage } from "../lib/api";
  import { formatBytes } from "../lib/format";
  import { THEMES, applyTheme } from "../lib/theme";
  import type { Destination, GameView } from "../lib/types";

  let { onfinish }: { onfinish: () => void } = $props();

  const STEPS = ["Boas-vindas", "Seus jogos", "Para onde mandar", "Tema"];
  let step = $state(0);
  let busy = $state(false);
  let error = $state<string | null>(null);

  let games = $state<GameView[] | null>(null);
  let destinations = $state<Destination[]>([]);
  let checked = $state<string[]>([]);
  let theme = $state("gamer");

  const visible = $derived((games ?? []).filter((g) => !g.large));
  const protectedCount = $derived(visible.filter((g) => g.priority === "low").length);
  const atRisk = $derived(visible.filter((g) => g.priority === "high").length);
  const uncertain = $derived(visible.filter((g) => g.priority === "medium").length);

  async function attempt(action: () => Promise<void>) {
    busy = true;
    error = null;
    try {
      await action();
    } catch (e) {
      error = errorMessage(e);
    } finally {
      busy = false;
    }
  }

  function start() {
    step = 1;
    attempt(async () => {
      games = await api.scan();
    });
  }

  let destinationsLoaded = false;

  function goToDestinations() {
    step = 2;
    attempt(async () => {
      destinations = await api.listDestinations();
      // Quem já tinha configurado (vindo de versão anterior) não perde os destinos,
      // inclusive um pendrive desplugado agora.
      if (!destinationsLoaded) {
        destinationsLoaded = true;
        const s = await api.getSettings();
        if (Array.isArray(s?.auto_destinations) && checked.length === 0) checked = [...s.auto_destinations];
      }
    });
  }

  function toggle(id: string) {
    checked = checked.includes(id) ? checked.filter((x) => x !== id) : [...checked, id];
  }

  function chooseOtherFolder() {
    attempt(async () => {
      const added = await api.addCustomFolder();
      if (added) {
        destinations = await api.listDestinations();
        if (!checked.includes(added.id)) checked = [...checked, added.id];
      }
    });
  }

  /** Depois de entrar numa conta de nuvem: ela já vem marcada como destino. */
  function accountChanged() {
    attempt(async () => {
      const before = new Set(destinations.map((d) => d.id));
      destinations = await api.listDestinations();
      for (const d of destinations) {
        if (d.kind.type === "cloud" && !before.has(d.id) && !checked.includes(d.id)) checked = [...checked, d.id];
      }
    });
  }

  function goToTheme() {
    attempt(async () => {
      await api.setAutoDestinations(checked);
      step = 3;
    });
  }

  function chooseTheme(id: string) {
    theme = applyTheme(id);
  }

  function finish() {
    attempt(async () => {
      await api.setTheme(theme);
      await api.completeWizard();
      onfinish();
    });
  }

  function skip() {
    attempt(async () => {
      await api.completeWizard();
      onfinish();
    });
  }

  function icon(d: Destination): string {
    if (d.kind.type === "synced_folder" || d.kind.type === "cloud") return "☁️";
    if (d.kind.type === "removable_drive") return "💾";
    return "📁";
  }
</script>

<div class="backdrop">
  <div class="wizard-window">
    <header class="top-bar">
      <span class="brand"><Logo size={22} /><span>Saves<span class="gg">GG</span></span></span>
      <button type="button" class="link" onclick={skip} disabled={busy}>Pular configuração</button>
    </header>

    <ol class="steps" aria-label="Passos">
      {#each STEPS as name, i (name)}
        <li class:done={i < step} class:current={i === step} aria-current={i === step ? "step" : undefined}>
          <span class="step-dot">{i < step ? "✓" : i + 1}</span>
          <span>{name}</span>
        </li>
      {/each}
    </ol>

    <main class="content">
      {#if error}<p class="error" role="alert">{error}</p>{/if}

      {#if step === 0}
        <h1>Bem-vindo ao SavesGG</h1>
        <p class="muted">
          Vou procurar os saves dos seus jogos neste PC, mostrar quais não têm cópia fora dele e copiar
          sozinho sempre que você fechar um jogo. Leva só um minuto.
        </p>
      {:else if step === 1}
        <h1>Seus jogos</h1>
        {#if games === null}
          <p class="muted" role="status">Procurando saves no PC… (pode levar alguns segundos)</p>
        {:else}
          <div class="summary">
            <span>Encontrei <strong>{visible.length} {visible.length === 1 ? "jogo" : "jogos"}</strong>:</span>
            <span class="chip ok">{protectedCount} {protectedCount === 1 ? "já protegido" : "já protegidos"}</span>
            <span class="chip at-risk">{atRisk} sem cópia fora do PC</span>
            {#if uncertain > 0}
              <span class="chip">{uncertain} com proteção incerta</span>
            {/if}
          </div>
          <ul class="games">
            {#each visible.slice(0, 8) as g (g.id)}
              <li>{g.name}</li>
            {/each}
            {#if visible.length > 8}<li class="muted">e mais {visible.length - 8}…</li>{/if}
          </ul>
        {/if}
      {:else if step === 2}
        <h1>Para onde mandar os saves?</h1>
        <p class="muted">Escolha um ou mais destinos. Uma pasta na nuvem ou um pendrive protegem contra formatação.</p>
        <ul class="destinations">
          {#each destinations as d (d.id)}
            <li>
              <label class="destination" class:checked={checked.includes(d.id)} class:unavailable={!d.available}>
                <span class="icon" aria-hidden="true">{icon(d)}</span>
                <span class="text">
                  <strong>{d.label}</strong>
                  <span class="muted">
                    {#if d.kind.type === "synced_folder"}Pasta sincronizada · recomendado{:else if d.kind.type === "removable_drive"}Disco externo{:else}Pasta neste PC{/if}
                    {#if d.free_bytes !== null}· {formatBytes(d.free_bytes)} livres{/if}
                  </span>
                  <CloudWarning destination={d} />
                </span>
                <input type="checkbox" checked={checked.includes(d.id)} disabled={!d.available}
                  onchange={() => toggle(d.id)} aria-label={d.label} />
              </label>
            </li>
          {/each}
          <li>
            <button type="button" class="destination dashed" onclick={chooseOtherFolder} disabled={busy}>
              <span class="icon" aria-hidden="true">＋</span>
              <span class="text"><strong>Escolher outra pasta…</strong><span class="muted">HD externo ou outra pasta</span></span>
            </button>
          </li>
        </ul>
        <div class="cloud-login">
          <CloudAccounts destinations={[]} status={[]} onchanged={accountChanged} />
        </div>
        {#if checked.length === 0}
          <p class="warning" role="status">
            Nenhum destino marcado: dá para seguir, mas o backup automático só começa depois que você escolher um em
            Configurações.
          </p>
        {/if}
        <p class="tip">O backup automático manda para cá sempre que você fechar um jogo. Dá para mudar depois em Configurações.</p>
      {:else}
        <h1>Escolha um tema</h1>
        <div class="theme-options" role="radiogroup" aria-label="Tema">
          {#each THEMES as t (t.id)}
            <label class="theme-option" class:checked={theme === t.id}>
              <input type="radio" name="wizard-theme" checked={theme === t.id} onchange={() => chooseTheme(t.id)}
                aria-label={t.name} />
              <span class="swatch" aria-hidden="true" style:background={t.swatch[0]}>
                <span style:background={t.swatch[1]}></span>
                <span class="dot" style:background={t.swatch[2]}></span>
              </span>
              <strong>{t.name}</strong>
              <span class="muted">{t.description}</span>
            </label>
          {/each}
        </div>
      {/if}
    </main>

    <footer class="footer">
      {#if step > 0}
        <button type="button" class="secondary-button" onclick={() => (step = step - 1)} disabled={busy}>Voltar</button>
      {/if}
      <span class="spacer"></span>
      {#if step === 0}
        <button type="button" class="primary-button" onclick={start}>Começar</button>
      {:else if step === 1}
        <button type="button" class="primary-button" onclick={goToDestinations} disabled={busy || games === null}>Continuar</button>
      {:else if step === 2}
        <span class="muted small-text">{checked.length} {checked.length === 1 ? "destino" : "destinos"}</span>
        <button type="button" class="primary-button" onclick={goToTheme} disabled={busy}>Continuar</button>
      {:else}
        <button type="button" class="primary-button" onclick={finish} disabled={busy}>Concluir</button>
      {/if}
    </footer>
  </div>
</div>

<style>
  .backdrop {
    min-height: 100vh;
    display: grid;
    place-items: center;
    padding: 24px;
    background: radial-gradient(circle at 50% 0%, var(--ok-bg), transparent 65%), var(--bg);
  }
  .wizard-window {
    width: min(860px, 100%);
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: calc(var(--radius) * 1.5);
    box-shadow: var(--glow);
    overflow: hidden;
    display: grid;
  }
  .top-bar {
    display: flex;
    justify-content: space-between;
    align-items: center;
    padding: 14px 24px;
    border-bottom: 1px solid var(--border);
  }
  .brand {
    display: flex;
    align-items: center;
    gap: 8px;
    font-weight: 800;
  }
  .gg {
    color: var(--brand);
  }
  .link {
    background: none;
    border: 0;
    color: var(--text-muted);
    text-decoration: underline;
  }
  .steps {
    display: grid;
    grid-template-columns: repeat(4, 1fr);
    list-style: none;
    padding: 20px 24px;
    margin: 0;
    border-bottom: 1px solid var(--border);
  }
  .steps li {
    display: grid;
    justify-items: center;
    gap: 6px;
    font-size: 0.8em;
    color: var(--text-muted);
  }
  .step-dot {
    width: 30px;
    height: 30px;
    border-radius: 50%;
    display: grid;
    place-items: center;
    border: 1px solid var(--border);
    background: var(--surface-2);
    font-weight: 700;
  }
  .done .step-dot {
    background: var(--accent);
    color: var(--accent-text);
    border-color: var(--accent);
  }
  .current {
    color: var(--accent) !important;
    font-weight: 700;
  }
  .current .step-dot {
    border: 2px solid var(--accent);
    box-shadow: var(--glow);
  }
  .content {
    padding: 28px 32px;
    display: grid;
    gap: 14px;
    min-height: 320px;
    align-content: start;
  }
  .content h1 {
    font-size: 1.8em;
  }
  .summary {
    display: flex;
    gap: 10px;
    align-items: center;
    flex-wrap: wrap;
    padding: 12px 16px;
    background: var(--surface-2);
    border: 1px solid var(--border);
    border-radius: var(--radius-small);
  }
  .chip.at-risk {
    color: var(--warning);
    border-color: var(--warning);
  }
  .games {
    columns: 2;
    margin: 0;
    padding-left: 20px;
  }
  .destinations {
    list-style: none;
    padding: 0;
    margin: 0;
    display: grid;
    gap: 10px;
  }
  .destination {
    width: 100%;
    display: grid;
    grid-template-columns: auto 1fr auto;
    gap: 14px;
    align-items: center;
    padding: 14px 16px;
    background: var(--surface-2);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    color: var(--text);
    text-align: left;
    cursor: pointer;
  }
  .destination.checked {
    border: 2px solid var(--accent);
    box-shadow: var(--glow);
  }
  .destination.unavailable {
    opacity: 0.5;
  }
  .dashed {
    border-style: dashed;
    background: transparent;
  }
  .icon {
    font-size: 1.5em;
  }
  .text {
    display: grid;
    gap: 2px;
  }
  .tip {
    font-size: 0.85em;
    color: var(--text-muted);
  }
  .warning {
    color: var(--warning);
  }
  .error {
    color: var(--danger);
  }
  .theme-options {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(140px, 1fr));
    gap: 12px;
  }
  .theme-option {
    display: grid;
    gap: 4px;
    padding: 10px;
    border: 1px solid var(--border);
    border-radius: var(--radius-small);
    background: var(--surface-2);
    cursor: pointer;
    position: relative;
  }
  .theme-option.checked {
    border: 2px solid var(--accent);
    box-shadow: var(--glow);
  }
  .theme-option input {
    position: absolute;
    opacity: 0;
    pointer-events: none;
  }
  .theme-option:has(input:focus-visible) {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  .swatch {
    display: flex;
    gap: 6px;
    align-items: center;
    height: 48px;
    border-radius: 8px;
    padding: 8px;
  }
  .swatch span {
    flex: 1;
    height: 100%;
    border-radius: 6px;
  }
  .swatch .dot {
    flex: 0 0 18px;
    height: 18px;
    border-radius: 50%;
  }
  .footer {
    display: flex;
    gap: 10px;
    align-items: center;
    padding: 16px 24px;
    border-top: 1px solid var(--border);
    background: var(--surface-2);
  }
  .small-text {
    font-size: 0.85em;
  }
</style>
