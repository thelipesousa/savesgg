<script lang="ts">
  import { api, errorMessage } from "../lib/api";
  import { formatBytes, formatDateTime } from "../lib/format";
  import { listen } from "@tauri-apps/api/event";
  import type { Destination, GameSnapshotsView, BatchItemView, RestorePlan, RestoreReport } from "../lib/types";

  let destinations = $state<Destination[]>([]);
  let destinationId = $state<string | null>(null);
  let games = $state<GameSnapshotsView[]>([]);
  let plan = $state<RestorePlan | null>(null);
  let folders = $state<Record<string, string>>({});
  let report = $state<RestoreReport | null>(null);
  let loading = $state(false);
  let error = $state<string | null>(null);
  /** Jogos marcados para restaurar em lote. */
  let checked = $state<Set<string>>(new Set());
  let progress = $state<{ done: number; total: number; game: string } | null>(null);
  let summary = $state<BatchItemView[] | null>(null);
  /** Destino em que o último lote rodou (o resumo e "Escolher pasta…" valem para ele). */
  let batchDestination = $state<string | null>(null);
  /** Lote em andamento: a tela fica só de leitura até terminar. */
  const busy = $derived(progress !== null);

  /** Pastas abertas nesta sessão (somem ao recarregar a lista de destinos detectados). */
  let opened = $state<Destination[]>([]);

  async function loadDestinations() {
    try {
      const found = (await api.listDestinations()).filter(
        // A conta de nuvem aparece sempre: as versões podem estar só lá (PC novo).
        (d) => d.available && (d.has_backup || d.kind.type === "cloud"),
      );
      destinations = [...found, ...opened.filter((a) => !found.some((d) => d.id === a.id))];
    } catch (e) {
      error = errorMessage(e);
    }
  }

  $effect(() => {
    loadDestinations();
  });

  async function openFolder() {
    error = null;
    try {
      const d = await api.openBackupFolder();
      if (!d) return;
      if (!opened.some((a) => a.id === d.id)) opened = [...opened, d];
      if (!destinations.some((x) => x.id === d.id)) destinations = [...destinations, d];
      await chooseDestination(d.id);
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function chooseDestination(id: string) {
    destinationId = id;
    plan = null;
    batchDestination = null;
    report = null;
    loading = true;
    error = null;
    summary = null;
    try {
      // Conta de nuvem: traz da nuvem as versões que ainda não estão neste PC.
      const destination = destinations.find((d) => d.id === id);
      if (destination?.kind.type === "cloud") {
        try {
          await api.pullFromCloud(id);
        } catch (e) {
          error = `Não deu para atualizar da nuvem: ${errorMessage(e)}`;
        }
      }
      games = await api.listSnapshots(id);
      checked = new Set(games.map((game) => game.game_id));
    } catch (e) {
      error = errorMessage(e);
    } finally {
      loading = false;
    }
  }

  async function prepareRestore(gameId: string, stem: string) {
    if (!destinationId) return;
    error = null;
    report = null;
    folders = {};
    try {
      plan = await api.planRestore(destinationId, gameId, stem);
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function chooseFolder(zipPath: string) {
    const p = await api.pickFolder();
    if (p) folders = { ...folders, [zipPath]: p };
  }

  /** A versão mais recente que não é de segurança (a lista vem da mais nova para a mais antiga). */
  function latestStem(game: GameSnapshotsView): string | undefined {
    return game.snapshots.find((s) => !s.safety)?.stem;
  }

  function toggle(id: string) {
    const next = new Set(checked);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    checked = next;
  }

  async function restoreSelected() {
    if (!destinationId || checked.size === 0) return;
    error = null;
    report = null;
    summary = null;
    const ids = games.map((game) => game.game_id).filter((id) => checked.has(id));
    const destination = destinationId;
    let stop: (() => void) | null = null;
    progress = { done: 0, total: ids.length, game: "" };
    try {
      stop = await listen<{ done: number; total: number; game: string }>("restore-progress", (ev) => {
        progress = ev.payload;
      });
      summary = await api.restoreMany(destination, ids);
      batchDestination = destination;
      games = await api.listSnapshots(destination);
    } catch (e) {
      error = errorMessage(e);
    } finally {
      stop?.();
      progress = null;
    }
  }

  async function togglePin(gameId: string, stem: string, pinned: boolean) {
    if (!destinationId) return;
    error = null;
    try {
      await api.setPinned(destinationId, gameId, stem, pinned);
      games = await api.listSnapshots(destinationId);
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function setKeep(gameId: string, value: string) {
    error = null;
    try {
      await api.setGameKeep(gameId, value === "" ? null : Number(value));
    } catch (e) {
      error = errorMessage(e);
    }
  }

  const KEEP_OPTIONS = [3, 5, 10, 20, 50];

  /** Abre o fluxo de um jogo (escolher pasta) na versão que o lote tentou restaurar. */
  function openGame(gameId: string) {
    if (batchDestination && batchDestination !== destinationId) return;
    const game = games.find((x) => x.game_id === gameId);
    const stem = game && latestStem(game);
    if (stem) prepareRestore(gameId, stem);
  }

  const restored = $derived(summary?.filter((r) => r.result.type === "restored") ?? []);
  const needFolder = $derived(summary?.filter((r) => r.result.type === "needs_folder") ?? []);
  const failed = $derived(summary?.filter((r) => r.result.type === "error") ?? []);

  const missing = $derived(plan ? plan.items.filter((i) => !i.target && !folders[i.zip_path]).length : 0);

  async function restore() {
    if (!plan || !destinationId) return;
    loading = true;
    error = null;
    try {
      report = await api.applyRestore(destinationId, plan.game_id, plan.stem, folders);
      plan = null;
      games = await api.listSnapshots(destinationId);
    } catch (e) {
      error = errorMessage(e);
    } finally {
      loading = false;
    }
  }
</script>

<h1>Restaurar saves</h1>
<p class="muted">Escolha onde está o backup. Cada save volta para o lugar certo neste PC.</p>

{#if error}<p class="error" role="alert">{error}</p>{/if}

{#if report}
  <div class="card ok" role="status">
    {report.restored} {report.restored === 1 ? "arquivo restaurado" : "arquivos restaurados"}.
    {#if report.safety_snapshot}
      Os saves que estavam aqui foram guardados antes, numa versão fixada ({report.safety_snapshot.stem}).
    {/if}
  </div>
{/if}

<section class="destinations">
  {#if destinations.length === 0}
    <p class="muted">Nenhum backup encontrado. Plugue o pendrive/HD ou confira a pasta da nuvem.</p>
    <button type="button" class="secondary-button" onclick={loadDestinations}>Procurar de novo</button>
  {/if}
  <button type="button" class="secondary-button" onclick={openFolder} disabled={busy}>
    Procurar backup em outra pasta…
  </button>
  {#each destinations as d (d.id)}
    <button
      type="button"
      class="card destination"
      class:active={d.id === destinationId}
      disabled={busy}
      onclick={() => chooseDestination(d.id)}
    >
      <strong>{d.label}</strong>
      <span class="muted mono">{d.root}</span>
    </button>
  {/each}
</section>

{#if loading}<p class="muted" role="status">Carregando…</p>{/if}

{#if progress}
  <div class="card" role="status">
    <p>Restaurando {progress.game || "…"} ({progress.done + 1} de {progress.total})</p>
    <progress max={progress.total} value={progress.done}></progress>
  </div>
{/if}

{#if summary && batchDestination === destinationId}
  <section class="card summary" aria-label="Resumo da restauração">
    <h2>{restored.length} {restored.length === 1 ? "restaurado" : "restaurados"}</h2>
    {#if needFolder.length > 0}
      <p>Precisam que você escolha a pasta:</p>
      <ul>
        {#each needFolder as r (r.game_id)}
          <li>
            {r.game_name}
            <button
              type="button"
              class="secondary-button"
              aria-label={`Escolher pasta para ${r.game_name}`}
              onclick={() => openGame(r.game_id)}>Escolher pasta…</button
            >
          </li>
        {/each}
      </ul>
    {/if}
    {#if failed.length > 0}
      <p class="error">Não foi possível restaurar:</p>
      <ul>
        {#each failed as r (r.game_id)}
          <li>{r.game_name}: {r.result.type === "error" ? r.result.message : ""}</li>
        {/each}
      </ul>
    {/if}
  </section>
{/if}

{#if destinationId && !plan}
  {#if games.length > 0}
    <div class="batch-actions">
      <button type="button" class="secondary-button" onclick={() => (checked = new Set(games.map((game) => game.game_id)))}>
        Marcar todos
      </button>
      <button type="button" class="secondary-button" onclick={() => (checked = new Set())}>Nenhum</button>
      <span class="spacer"></span>
      <button
        type="button"
        class="primary-button"
        disabled={checked.size === 0 || progress !== null}
        onclick={restoreSelected}>Restaurar selecionados ({checked.size})</button
      >
    </div>
  {/if}
  <ul class="games">
    {#each games as game (game.game_id)}
      <li class="card">
        <label class="game-title">
          <input type="checkbox" checked={checked.has(game.game_id)} onchange={() => toggle(game.game_id)} />
          <h3>{game.game_name}</h3>
        </label>
        <label class="keep muted">
          Guardar:
          <select
            aria-label={`Versões guardadas de ${game.game_name}`}
            value={game.keep === null || game.keep === undefined ? "" : String(game.keep)}
            onchange={(e) => setKeep(game.game_id, (e.currentTarget as HTMLSelectElement).value)}
          >
            <option value="">padrão</option>
            {#each KEEP_OPTIONS as n (n)}<option value={String(n)}>{n}</option>{/each}
          </select>
        </label>
        <ul class="versions">
          {#each game.snapshots as s (s.stem)}
            <li>
              <span>{formatDateTime(s.created)}</span>
              {#if s.stem === latestStem(game)}<span class="chip ok">mais recente</span>{/if}
              {#if s.safety}
                <span class="chip" title="Cópia do que estava no PC antes de uma restauração">versão de segurança</span>
              {/if}
              {#if s.pinned}<span class="chip" title="Versão fixada: nunca é apagada">📌 fixada</span>{/if}
              <span class="muted">{formatBytes(s.total_bytes)}</span>
              <span class="spacer"></span>
              <button
                type="button"
                class="secondary-button"
                disabled={busy}
                onclick={() => togglePin(game.game_id, s.stem, !s.pinned)}
              >
                {s.pinned ? "Desafixar" : "Fixar"}
              </button>
              <button
                type="button"
                class="secondary-button"
                disabled={busy}
                onclick={() => prepareRestore(game.game_id, s.stem)}
              >
                Restaurar
              </button>
            </li>
          {/each}
        </ul>
      </li>
    {/each}
  </ul>
{/if}

{#if plan}
  <section class="card plan">
    <h2>Restaurar {plan.game_name}</h2>
    <p class="muted mono">Versão {plan.stem}</p>
    {#if plan.conflicts > 0}
      <p class="warning">
        {plan.conflicts} {plan.conflicts === 1 ? "arquivo já existe" : "arquivos já existem"} neste PC.
        Eles serão guardados numa versão fixada antes de serem substituídos.
      </p>
    {/if}
    <ul class="items">
      {#each plan.items as item (item.zip_path)}
        <li>
          <span class="mono">{item.template}</span>
          {#if item.target}
            <span class="chip ok">{item.exists ? "vai substituir" : "pronto"}</span>
          {:else if folders[item.zip_path]}
            <span class="chip ok mono">{folders[item.zip_path]}</span>
          {:else}
            <button type="button" class="secondary-button" onclick={() => chooseFolder(item.zip_path)}>Escolher pasta…</button>
          {/if}
        </li>
      {/each}
    </ul>
    <div class="actions">
      <button type="button" class="secondary-button" onclick={() => (plan = null)}>Voltar</button>
      <span class="spacer"></span>
      {#if missing > 0}<span class="muted">{missing} sem pasta (serão pulados)</span>{/if}
      <button type="button" class="primary-button" onclick={restore} disabled={loading}>Restaurar agora</button>
    </div>
  </section>
{/if}

<style>
  h1 {
    margin-bottom: 4px;
  }
  .destinations {
    display: flex;
    flex-wrap: wrap;
    gap: 12px;
    margin: 20px 0;
  }
  .destination {
    display: grid;
    gap: 4px;
    text-align: left;
    color: var(--text);
    min-width: 260px;
  }
  .destination.active {
    border-color: var(--accent);
  }
  .games,
  .versions,
  .items {
    list-style: none;
    padding: 0;
    margin: 0;
    display: grid;
    gap: 10px;
  }
  .versions {
    margin-top: 10px;
    gap: 6px;
  }
  .versions li,
  .items li {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .versions button {
    padding: 4px 14px;
  }
  .keep {
    display: inline-flex;
    gap: 6px;
    align-items: center;
    font-size: 0.9em;
  }
  .batch-actions {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-bottom: 12px;
  }
  .game-title {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .summary ul {
    list-style: none;
    padding: 0;
    display: grid;
    gap: 6px;
  }
  progress {
    width: 100%;
  }
  .plan {
    display: grid;
    gap: 12px;
  }
  .error {
    color: var(--danger);
  }
  .warning {
    color: var(--warning);
  }
  .ok {
    border-color: var(--ok);
  }
</style>
