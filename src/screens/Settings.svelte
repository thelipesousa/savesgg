<script lang="ts">
  import CloudWarning from "../components/CloudWarning.svelte";
  import CloudAccounts from "../components/CloudAccounts.svelte";
  import { listen } from "@tauri-apps/api/event";
  import { api, errorMessage } from "../lib/api";
  import { formatBytes } from "../lib/format";
  import type { AutoStatusView, Destination, IgnoredView, SettingsView, CloudStatus } from "../lib/types";
  import { THEMES, applyTheme } from "../lib/theme";

  let settings = $state<SettingsView | null>(null);
  let destinations = $state<Destination[]>([]);
  let error = $state<string | null>(null);

  let dismissed = $state<IgnoredView[]>([]);
  let cloudStatus = $state<CloudStatus[]>([]);

  $effect(() => {
    api
      .autoStatus()
      .then((s) => (cloudStatus = s?.cloud ?? []))
      .catch(() => {});
    const stop = listen<AutoStatusView>("auto-status", (ev) => {
      cloudStatus = ev.payload.cloud ?? [];
    });
    return () => {
      stop.then((f) => f()).catch(() => {});
    };
  });

  async function load() {
    try {
      [settings, destinations] = await Promise.all([api.getSettings(), api.listDestinations()]);
      dismissed = (await api.ignoredGames()) ?? [];
    } catch (e) {
      error = errorMessage(e);
    }
  }

  $effect(() => {
    load();
  });

  async function save(action: () => Promise<void>) {
    error = null;
    try {
      await action();
    } catch (e) {
      error = errorMessage(e);
      await load();
    }
  }

  function toggleDestination(id: string) {
    if (!settings) return;
    const current = settings.auto_destinations;
    const ids = current.includes(id) ? current.filter((x) => x !== id) : [...current, id];
    settings = { ...settings, auto_destinations: ids };
    save(() => api.setAutoDestinations(ids));
  }

  function toggleAutostart() {
    if (!settings) return;
    const enabled = !settings.autostart;
    settings = { ...settings, autostart: enabled };
    save(() => api.setAutostart(enabled));
  }

  function togglePause() {
    if (!settings) return;
    const paused = !settings.auto_paused;
    settings = { ...settings, auto_paused: paused };
    save(() => api.setPaused(paused));
  }

  function chooseTheme(id: string) {
    if (!settings) return;
    settings = { ...settings, theme: applyTheme(id) };
    save(() => api.setTheme(id));
  }

  function chooseGameView(view: "lista" | "grade") {
    if (!settings) return;
    settings = { ...settings, game_view: view };
    save(() => api.setGameView(view));
  }

  // Destinos escolhidos que não aparecem agora (ex.: pendrive desplugado).
  const missing = $derived(
    settings ? settings.auto_destinations.filter((id) => !destinations.some((d) => d.id === id)) : [],
  );

  function icon(d: Destination): string {
    if (d.kind.type === "synced_folder" || d.kind.type === "cloud") return "☁️";
    if (d.kind.type === "removable_drive") return "💾";
    return "📁";
  }

  let versionsError = $state<string | null>(null);

  async function bringBack(id: string) {
    await save(async () => {
      await api.confirmHeuristic(id, true);
      dismissed = dismissed.filter((d) => d.id !== id);
    });
  }

  async function saveVersions(value: string) {
    if (!settings) return;
    const n = Number(value);
    versionsError = null;
    if (n === settings.keep_versions) return;
    try {
      await api.setKeepVersions(n);
      settings = { ...settings, keep_versions: n };
    } catch (e) {
      versionsError = errorMessage(e);
    }
  }
</script>

<h1>Configurações</h1>

{#if error}<p class="error" role="alert">{error}</p>{/if}

{#if settings}
  <section class="card settings-section">
    <h2>Contas na nuvem</h2>
    <p class="muted">Entre na sua conta e os backups sobem direto para o seu Google Drive, na pasta "SavesGG Backups".</p>
    <CloudAccounts destinations={destinations} status={cloudStatus} onchanged={load} />
  </section>

  <section class="card settings-section">
    <h2>Destinos do backup automático</h2>
    <p class="muted">Quando você fecha um jogo, os saves vão sozinhos para cá.</p>
    {#if settings.auto_destinations.length === 0}
      <p class="warning" role="status">Nenhum destino escolhido: o backup automático não vai copiar nada.</p>
    {/if}
    <ul class="destination-list">
      {#each destinations as d (d.id)}
        <li class:unavailable={!d.available}>
          <label>
            <input
              type="checkbox"
              checked={settings.auto_destinations.includes(d.id)}
              onchange={() => toggleDestination(d.id)}
              aria-label={d.label}
            />
            <span class="icon" aria-hidden="true">{icon(d)}</span>
            <span class="name">{d.label}</span>
            <span class="details">
              {#if !d.available}indisponível agora{/if}
              {#if d.free_bytes !== null}{formatBytes(d.free_bytes)} livres{/if}
            </span>
          </label>
          <CloudWarning destination={d} />
        </li>
      {/each}
      {#each missing as id (id)}
        <li class="unavailable">
          <label>
            <input type="checkbox" checked onchange={() => toggleDestination(id)} aria-label={`Destino desconectado ${id}`} />
            <span class="icon" aria-hidden="true">💾</span>
            <span class="name">Desconectado agora</span>
            <span class="details">os backups esperam na fila até ele voltar</span>
          </label>
        </li>
      {/each}
    </ul>
  </section>

  <section class="card settings-section">
    <h2>Aparência</h2>
    <div class="theme-options" role="radiogroup" aria-label="Tema">
      {#each THEMES as t (t.id)}
        <label class="theme-option" class:current={settings.theme === t.id}>
          <input type="radio" name="theme" value={t.id} checked={settings.theme === t.id}
            onchange={() => chooseTheme(t.id)} aria-label={t.name} />
          <span class="swatch" aria-hidden="true" style:background={t.swatch[0]}>
            <span style:background={t.swatch[1]}></span>
            <span class="dot" style:background={t.swatch[2]}></span>
          </span>
          <strong>{t.name}</strong>
          <span class="muted">{t.description}</span>
        </label>
      {/each}
    </div>
    <div class="game-view" role="radiogroup" aria-label="Exibição dos jogos">
      <span>Jogos em:</span>
      {#each [["lista", "Lista"], ["grade", "Grade"]] as [v, name] (v)}
        <label class="chip" class:ok={settings.game_view === v}>
          <input type="radio" name="game-view" value={v} checked={settings.game_view === v}
            onchange={() => chooseGameView(v as "lista" | "grade")} aria-label={name} />
          {name}
        </label>
      {/each}
    </div>
  </section>

  <section class="card settings-section">
    <h2>Funcionamento</h2>
    {#if settings.portable}
      <p class="muted">
        Versão portable: tudo fica na pasta <code>dados</code> ao lado do SavesGG. Ela não inicia
        com o Windows; abra o SavesGG quando plugar o pendrive.
      </p>
    {:else}
      <label class="option">
        <input type="checkbox" checked={settings.autostart} onchange={toggleAutostart} aria-label="Iniciar com o Windows" />
        <span>
          <strong>Iniciar com o Windows</strong>
          <span class="muted">Abre minimizado na bandeja, sem atrapalhar.</span>
        </span>
      </label>
    {/if}
    <label class="option">
      <input type="checkbox" checked={settings.auto_paused} onchange={togglePause} aria-label="Pausar backup automático" />
      <span>
        <strong>Pausar backup automático</strong>
        <span class="muted">Os backups ficam agendados e voltam quando você retomar.</span>
      </span>
    </label>
    <label class="versions-field">
      Versões guardadas por jogo
      <input
        type="number"
        min="1"
        max="100"
        value={settings.keep_versions}
        onblur={(e) => saveVersions((e.currentTarget as HTMLInputElement).value)}
      />
      <span class="muted">(as fixadas nunca são apagadas)</span>
    </label>
    {#if versionsError}<p class="error" role="alert">{versionsError}</p>{/if}
  </section>

  <section class="card">
    <h2>Possíveis saves descartados</h2>
    {#if dismissed.length === 0}
      <p class="muted">Nenhum descartado.</p>
    {:else}
      <ul class="dismissed">
        {#each dismissed as d (d.id)}
          <li>
            <span>{d.name}</span>
            <button
              type="button"
              class="secondary-button"
              aria-label={`Trazer de volta ${d.name}`}
              onclick={() => bringBack(d.id)}>Trazer de volta</button
            >
          </li>
        {/each}
      </ul>
    {/if}
  </section>
{:else if !error}
  <p class="muted">Carregando…</p>
{/if}

<style>
  .dismissed {
    list-style: none;
    padding: 0;
    display: grid;
    gap: 6px;
  }
  .dismissed li {
    display: flex;
    justify-content: space-between;
    align-items: center;
  }
  .versions-field {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }
  .versions-field input {
    width: 5em;
  }
  h1 {
    margin-bottom: 16px;
  }
  .settings-section {
    display: grid;
    gap: 10px;
    max-width: 760px;
    margin-bottom: 16px;
  }
  .settings-section h2 {
    font-size: 1.1em;
  }
  .option {
    display: flex;
    gap: 12px;
    align-items: flex-start;
    cursor: pointer;
  }
  .option span {
    display: grid;
    gap: 2px;
  }
  .theme-options {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(130px, 1fr));
    gap: 10px;
  }
  .theme-option {
    display: grid;
    gap: 4px;
    padding: 10px;
    border: 1px solid var(--border);
    border-radius: var(--radius-small);
    background: var(--surface-2);
    cursor: pointer;
  }
  .theme-option.current {
    border-color: var(--accent);
    box-shadow: var(--glow);
  }
  .theme-option input,
  .game-view input {
    position: absolute;
    opacity: 0;
    pointer-events: none;
  }
  .theme-option:has(input:focus-visible),
  .game-view label:has(input:focus-visible) {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  .swatch {
    display: flex;
    gap: 6px;
    align-items: center;
    height: 44px;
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
  .game-view {
    display: flex;
    gap: 8px;
    align-items: center;
  }
  .game-view label {
    cursor: pointer;
    position: relative;
  }
  .error {
    color: var(--danger);
  }
  .warning {
    color: var(--warning);
  }
</style>
