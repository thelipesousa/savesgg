<script lang="ts">
  import { api, errorMessage } from "../lib/api";
  import { formatBytes, formatRelative } from "../lib/format";
  import type { BackupResultView, Destination, GameView } from "../lib/types";
  import { listen } from "@tauri-apps/api/event";
  import type { AutoStatusView } from "../lib/types";
  import GameRow from "../components/GameRow.svelte";
  import GameCard from "../components/GameCard.svelte";
  import AddGame from "../components/AddGame.svelte";
  import ConsoleHome from "../components/ConsoleHome.svelte";
  import DestinationPicker from "../components/DestinationPicker.svelte";
  import AutoStatus from "../components/AutoStatus.svelte";
  import DriveNotice from "../components/DriveNotice.svelte";

  let status = $state<AutoStatusView | null>(null);
  let gameView = $state<"lista" | "grade">("lista");
  let theme = $state("gamer");
  let drive = $state<Destination | null>(null);

  $effect(() => {
    api
      .getSettings()
      .then((s) => {
        gameView = s?.game_view === "grade" ? "grade" : "lista";
        theme = s?.theme ?? "gamer";
      })
      .catch(() => {});
    let heardStatus = false;
    const stop = [
      listen<AutoStatusView>("auto-status", (e) => {
        heardStatus = true;
        // A busca pode ter terminado antes de esta tela começar a ouvir.
        if (status?.scanning && !e.payload.scanning && !scanned) loadCachedScan();
        status = e.payload;
      }),
      listen<Destination>("drive-plugged", (e) => (drive = e.payload)),
      listen<string>("drive-removed", (e) => {
        if (drive?.id === e.payload) drive = null;
      }),
      // A varredura do motor ao abrir termina depois que a tela já apareceu.
      listen<GameView[]>("scan-finished", async (e) => {
        if (scanning || !Array.isArray(e.payload)) return;
        // Pede a lista de agora: um jogo pode ter sido descartado durante a busca.
        const current = await api.cachedScan().catch(() => null);
        if (scanning) return;
        games = Array.isArray(current) ? current : e.payload;
        scanned = true;
      }),
    ];
    // Só pergunta o estado depois de estar ouvindo: senão o fim da busca poderia se perder
    // no meio e a tela ficaria presa em "Procurando".
    Promise.allSettled(stop).then(() => {
      api
        .autoStatus()
        .then((s) => {
          if (!heardStatus) status = s;
        })
        .catch(() => {});
      // O motor já escaneou ao abrir o app: mostra sem pedir para escanear de novo.
      loadCachedScan();
    });
    return () => stop.forEach((p) => p.then((f) => f()));
  });

  let games = $state<GameView[]>([]);
  let scanned = $state(false);
  let scanning = $state(false);
  const firstScan = $derived(!scanned && status?.scanning === true);
  let error = $state<string | null>(null);
  let selected = $state<string[]>([]);
  let showLarge = $state(false);

  let picker = $state<{ ids: string[]; destinations: Destination[] } | null>(null);
  let copying = $state(false);
  let result = $state<BackupResultView[] | null>(null);

  const regularGames = $derived(games.filter((g) => !g.large));
  const largeGames = $derived(games.filter((g) => g.large));
  const atRisk = $derived(regularGames.filter((g) => g.priority === "high"));
  const lastBackup = $derived(
    games.map((g) => g.last_backup).filter((d): d is string => !!d).sort().at(-1) ?? null,
  );
  const totalBytes = $derived(regularGames.reduce((s, g) => s + g.total_bytes, 0));

  function loadCachedScan() {
    api
      .cachedScan()
      .then((v) => {
        if (Array.isArray(v) && !scanned) {
          games = v;
          scanned = true;
        }
      })
      .catch(() => {});
  }

  async function runScan() {
    scanning = true;
    error = null;
    try {
      games = await api.scan();
      scanned = true;
      selected = selected.filter((id) => games.some((g) => g.id === id));
    } catch (e) {
      error = errorMessage(e);
    } finally {
      scanning = false;
    }
  }

  function toggle(id: string) {
    selected = selected.includes(id) ? selected.filter((s) => s !== id) : [...selected, id];
  }

  async function openPicker(ids: string[]) {
    if (ids.length === 0) return;
    try {
      picker = { ids, destinations: await api.listDestinations() };
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function addFolder() {
    if (!picker) return;
    try {
      const added = await api.addCustomFolder();
      if (added) picker = { ...picker, destinations: await api.listDestinations() };
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function copy(destIds: string[]) {
    if (!picker) return;
    const ids = picker.ids;
    picker = null;
    copying = true;
    error = null;
    try {
      result = await api.backupNow(ids, destIds);
      await runScan();
    } catch (e) {
      error = errorMessage(e);
    } finally {
      copying = false;
    }
  }

  async function confirmGame(id: string, keep: boolean) {
    try {
      await api.confirmHeuristic(id, keep);
      if (keep) {
        games = games.map((g) => (g.id === id ? { ...g, confirmed: true } : g));
      } else {
        games = games.filter((g) => g.id !== id);
        selected = selected.filter((s) => s !== id);
      }
    } catch (e) {
      error = errorMessage(e);
    }
  }

  let adding = $state(false);

  async function removeManual(id: string) {
    try {
      games = await api.removeManualGame(id);
      selected = selected.filter((s) => s !== id);
    } catch (e) {
      error = errorMessage(e);
    }
  }

  const nameOf = (id: string) => games.find((g) => g.id === id)?.name ?? id;
  const created = $derived(result?.filter((r) => r.status === "created").length ?? 0);
  const unchanged = $derived(result?.filter((r) => r.status === "unchanged").length ?? 0);
  const failures = $derived(result?.filter((r) => r.status === "error") ?? []);
</script>

<section class="banner card">
  <div>
    <h1>Seus saves, protegidos</h1>
    <p class="muted">
      {#if scanned}
        {regularGames.length} jogos encontrados · último backup {formatRelative(lastBackup)}
      {:else if firstScan}
        Procurando os saves dos seus jogos… Pode levar alguns segundos.
      {:else}
        Escaneie o PC para encontrar os saves dos seus jogos.
      {/if}
    </p>
    <AutoStatus {status} />
  </div>
  <button type="button" class="primary-button large" onclick={runScan} disabled={scanning || firstScan || copying}>
    {scanning || firstScan ? "Escaneando…" : scanned ? "Escanear de novo" : "Escanear PC"}
  </button>
</section>

{#if drive}
  <DriveNotice {drive} onclose={() => (drive = null)} />
{/if}

{#if error}
  <p class="error" role="alert">{error}</p>
{/if}

<div class="add-row">
  {#if !adding}
    <button type="button" class="secondary-button" onclick={() => (adding = true)}>Adicionar jogo</button>
  {/if}
</div>
{#if adding}
  <AddGame
    onadded={(list) => {
      games = list;
      scanned = true;
      adding = false;
    }}
    onclose={() => (adding = false)}
  />
{/if}

{#if copying}
  <p class="warning" role="status">Copiando saves…</p>
{/if}

{#if result}
  <div class="card result" role="status">
    <strong>Backup concluído:</strong>
    {created} {created === 1 ? "versão nova" : "versões novas"}{#if unchanged > 0}, {unchanged} sem mudança{/if}.
    {#each failures as f (f.game_id + f.destination_id)}
      <p class="error">{nameOf(f.game_id) || "Destino"}: {f.message}</p>
    {/each}
    <button type="button" class="close-button" aria-label="Fechar" onclick={() => (result = null)}>×</button>
  </div>
{/if}

{#if scanned && theme === "console" && regularGames.length > 0}
  <ConsoleHome games={regularGames} onbackup={(id) => openPicker([id])} />
{/if}

{#if scanned}
  <section class="summary">
    <div class="card">
      <span class="muted">Jogos encontrados</span>
      <strong>{regularGames.length}</strong>
    </div>
    <div class="card at-risk">
      <span class="muted">Sem cópia fora do PC</span>
      <strong>{atRisk.length}</strong>
    </div>
    <div class="card">
      <span class="muted">Tamanho dos saves</span>
      <strong>{formatBytes(totalBytes)}</strong>
    </div>
  </section>

  <div class="toolbar">
    <h2>Jogos <span class="muted">(ordenados por prioridade)</span></h2>
    <span class="spacer"></span>
    <button type="button" class="secondary-button" disabled={atRisk.length === 0 || copying}
      onclick={() => openPicker(atRisk.map((g) => g.id))}>
      Fazer backup de todos em risco
    </button>
    <button type="button" class="primary-button" disabled={selected.length === 0 || copying}
      onclick={() => openPicker(selected)}>
      Fazer backup dos selecionados ({selected.length})
    </button>
  </div>

  {#if regularGames.length === 0}
    <p class="muted">Nenhum save encontrado. Se algum jogo ficou de fora, ele poderá ser adicionado à mão em breve.</p>
  {/if}

  {#if gameView === "grade"}
    <ul class="game-grid">
      {#each regularGames as g (g.id)}
        <GameCard game={g} selected={selected.includes(g.id)} ontoggle={() => toggle(g.id)}
          onconfirm={(keep) => confirmGame(g.id, keep)} onremove={() => removeManual(g.id)} />
      {/each}
    </ul>
  {:else}
    <ul class="game-list">
      {#each regularGames as g (g.id)}
        <GameRow game={g} selected={selected.includes(g.id)} ontoggle={() => toggle(g.id)}
          onconfirm={(keep) => confirmGame(g.id, keep)} onremove={() => removeManual(g.id)} />
      {/each}
    </ul>
  {/if}

  {#if largeGames.length > 0}
    <details class="large-games" bind:open={showLarge}>
      <summary>Grandes demais — confirmar ({largeGames.length})</summary>
      <p class="muted">Estes passam de 2 GB. Confira se são mesmo saves antes de copiar.</p>
      <ul class="game-list">
        {#each largeGames as g (g.id)}
          <GameRow game={g} selected={selected.includes(g.id)} ontoggle={() => toggle(g.id)} />
        {/each}
      </ul>
    </details>
  {/if}
{/if}

{#if picker}
  <DestinationPicker destinations={picker.destinations} preselected={[]} onconfirm={copy}
    oncancel={() => (picker = null)} onaddfolder={addFolder} />
{/if}

<style>
  .add-row {
    display: flex;
    justify-content: flex-end;
    margin: 8px 0;
  }
  .banner {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    background: var(--banner);
  }
  .banner h1 {
    font-size: 1.6em;
    margin-bottom: 4px;
  }
  .large {
    font-size: 1.05em;
    padding: 12px 28px;
  }
  .summary {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 16px;
    margin: 20px 0;
  }
  .summary .card {
    display: grid;
    gap: 6px;
  }
  .summary strong {
    font-size: 2em;
    font-family: var(--heading-font);
  }
  .at-risk strong {
    color: var(--danger);
  }
  .toolbar {
    display: flex;
    align-items: center;
    gap: 10px;
    margin: 8px 0 14px;
  }
  .toolbar h2 {
    font-size: 1.2em;
  }
  .toolbar h2 .muted {
    font-size: 0.7em;
    font-weight: 400;
  }
  .game-list {
    display: grid;
    gap: 10px;
    padding: 0;
    margin: 0;
  }
  .game-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(160px, 1fr));
    gap: 14px;
    padding: 0;
    margin: 0;
  }
  .large-games {
    margin-top: 20px;
  }
  .large-games summary {
    cursor: pointer;
    color: var(--warning);
    margin-bottom: 10px;
  }
  .error {
    color: var(--danger);
  }
  .warning {
    color: var(--warning);
  }
  .result {
    margin-top: 16px;
    position: relative;
  }
  .close-button {
    position: absolute;
    top: 8px;
    right: 12px;
    background: none;
    border: 0;
    color: var(--text-muted);
    font-size: 1.4em;
  }
</style>
