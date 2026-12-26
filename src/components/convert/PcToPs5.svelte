<script lang="ts">
  import { untrack } from "svelte";
  import { api, errorMessage } from "../../lib/api";
  import { formatDateTime } from "../../lib/format";
  import type { Gta6ExportRow, Gta6Inspection, Gta6Target, Gta6TargetView } from "../../lib/types";
  import KeyFileNotice from "./KeyFileNotice.svelte";

  let statusLoaded = $state(false);
  let keysReady = $state(false);
  let targets = $state<Gta6TargetView[]>([]);

  let selectedTarget = $state<Gta6Target>("vodka");
  let sourceName = $state<string | null>(null);
  let rows = $state<Gta6ExportRow[]>([]);
  let selectedSlots = $state<Set<string>>(new Set());
  // A lista na tela é de outro destino ou falhou: não vale para gerar.
  let stale = $state(false);

  let error = $state<string | null>(null);
  let successMessage = $state<{ count: number; folder: string } | null>(null);
  let actionBusy = $state(false);

  // Controla respostas fora de ordem ao trocar de destino ou atualizar.
  let refreshSeq = 0;
  let activeSeq = $state<number | null>(null);
  const loading = $derived(activeSeq !== null);

  let confirmOpen = $state(false);
  let cancelButton = $state<HTMLButtonElement | null>(null);

  const currentFolder = $derived(folderOf(selectedTarget));

  const selectedRows = $derived(rows.filter((r) => isSelectable(r) && selectedSlots.has(r.slot)));
  const olderSelected = $derived(selectedRows.filter((r) => r.status === "older_than_ps5"));

  const canExport = $derived(
    statusLoaded &&
      keysReady &&
      currentFolder !== null &&
      sourceName !== null &&
      selectedRows.length > 0 &&
      !stale &&
      !actionBusy &&
      !loading,
  );

  function folderOf(target: Gta6Target): string | null {
    return targets.find((t) => t.target === target)?.folder ?? null;
  }

  function targetLabel(target: Gta6Target): string {
    return target === "vodka" ? "VODKA" : "Victory";
  }

  function isSelectable(row: Gta6ExportRow): boolean {
    return row.status === "ready" || row.status === "older_than_ps5";
  }

  function dateOrDash(iso: string | null): string {
    return iso ? formatDateTime(iso) : "—";
  }

  function applyRows(next: Gta6ExportRow[], preserve: boolean) {
    // Quem passou a ser mais antigo que o do PS5 volta a desmarcado: era outra escolha.
    const previous = new Set(
      [...selectedSlots].filter((slot) => {
        const before = rows.find((r) => r.slot === slot)?.status;
        const now = next.find((r) => r.slot === slot)?.status;
        return now !== "older_than_ps5" || before === "older_than_ps5";
      }),
    );
    const hadSelection = selectedSlots.size > 0;
    stale = false;
    rows = next;
    if (preserve && hadSelection) {
      selectedSlots = new Set(next.filter((r) => isSelectable(r) && previous.has(r.slot)).map((r) => r.slot));
    } else {
      selectedSlots = new Set(next.filter((r) => r.status === "ready").map((r) => r.slot));
    }
  }

  async function loadStatus() {
    try {
      const status = await api.gta6Status();
      keysReady = status.keys_ready;
      targets = status.targets;
      statusLoaded = true;
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function refresh(target: Gta6Target, preserve: boolean, known?: Gta6Inspection | null) {
    const seq = ++refreshSeq;
    activeSeq = seq;
    stale = true;
    try {
      const inspection = known ?? (await api.gta6Inspect(target));
      if (seq !== refreshSeq) return;
      sourceName = inspection ? inspection.source_name : null;
      if (!inspection || !keysReady || !folderOf(target)) {
        applyRows([], false);
        return;
      }
      const result = await api.gta6ExportPreview(target);
      if (seq !== refreshSeq) return;
      applyRows(result, preserve);
    } catch (e) {
      if (seq !== refreshSeq) return;
      error = errorMessage(e);
    } finally {
      if (activeSeq === seq) activeSeq = null;
    }
  }

  async function init() {
    await loadStatus();
    if (statusLoaded) await refresh(selectedTarget, false);
  }

  $effect(() => {
    untrack(() => {
      init();
    });
  });

  $effect(() => {
    if (confirmOpen) cancelButton?.focus();
  });

  async function handlePickSource() {
    error = null;
    successMessage = null;
    actionBusy = true;
    try {
      const result = await api.gta6PickSource(selectedTarget, false);
      if (result === null) return;
      await refresh(selectedTarget, false, result);
    } catch (e) {
      error = errorMessage(e);
    } finally {
      actionBusy = false;
    }
  }

  async function handlePickKeys() {
    error = null;
    actionBusy = true;
    try {
      const saved = await api.gta6PickKeys();
      if (!saved) return;
      await loadStatus();
      await refresh(selectedTarget, true);
    } catch (e) {
      error = errorMessage(e);
    } finally {
      actionBusy = false;
    }
  }

  async function handleForgetKeys() {
    error = null;
    actionBusy = true;
    try {
      await api.gta6ForgetKeys();
      await loadStatus();
      await refresh(selectedTarget, true);
    } catch (e) {
      error = errorMessage(e);
    } finally {
      actionBusy = false;
    }
  }

  async function handlePickTargetFolder() {
    error = null;
    actionBusy = true;
    try {
      const updated = await api.gta6PickTargetFolder(selectedTarget);
      if (!updated) return;
      const exists = targets.some((t) => t.target === updated.target);
      targets = exists
        ? targets.map((t) => (t.target === updated.target ? updated : t))
        : [...targets, updated];
      await refresh(selectedTarget, true);
    } catch (e) {
      error = errorMessage(e);
    } finally {
      actionBusy = false;
    }
  }

  function handleTargetChange(next: Gta6Target) {
    if (next === selectedTarget) return;
    selectedTarget = next;
    error = null;
    successMessage = null;
    refresh(next, false);
  }

  async function handleReload() {
    error = null;
    successMessage = null;
    if (!statusLoaded) await loadStatus();
    if (statusLoaded) await refresh(selectedTarget, true);
  }

  function toggleSlot(slot: string) {
    const next = new Set(selectedSlots);
    if (next.has(slot)) next.delete(slot);
    else next.add(slot);
    selectedSlots = next;
  }

  function handleExportClick() {
    if (!canExport) return;
    error = null;
    successMessage = null;
    if (olderSelected.length > 0) {
      confirmOpen = true;
      return;
    }
    executeExport();
  }

  async function executeExport() {
    const allowOlder = confirmOpen;
    confirmOpen = false;
    if (!canExport) return;
    const target = selectedTarget;
    const slots = selectedRows.map((r) => r.slot);
    if (slots.length === 0) return;

    error = null;
    successMessage = null;
    actionBusy = true;
    try {
      const result = await api.gta6Export(target, slots, allowOlder);
      if (result === null) return;
      successMessage = { count: slots.length, folder: result.folder };
    } catch (e) {
      error = errorMessage(e);
    } finally {
      actionBusy = false;
    }
  }

  function handleWindowKeydown(event: KeyboardEvent) {
    if (event.key === "Escape" && confirmOpen && !actionBusy) confirmOpen = false;
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

<!-- Com a janela de confirmação aberta, o resto não recebe foco nem clique. -->
<div class="converter-page" inert={confirmOpen}>
  {#if error}
    <p class="error-text" role="alert">{error}</p>
  {/if}

  {#if successMessage}
    <div class="cartao status-ok" role="status">
      <p>
        {successMessage.count === 1
          ? `1 save pronto em ${successMessage.folder}.`
          : `${successMessage.count} saves prontos em ${successMessage.folder}.`}
      </p>
      <p class="muted">
        Eles ainda não estão no PS5: siga o arquivo COMO ENVIAR AO PS5.txt dessa pasta.
      </p>
    </div>
  {/if}

  <fieldset class="cartao step-card target-fieldset">
    <legend class="fieldset-legend">1. Saves do PC</legend>
    <div class="target-options">
      <label class="target-option" class:selected={selectedTarget === "vodka"}>
        <input
          type="radio"
          name="gta6-export-target"
          value="vodka"
          checked={selectedTarget === "vodka"}
          disabled={actionBusy}
          onchange={() => handleTargetChange("vodka")}
        />
        <span class="target-copy">
          <strong>VODKA</strong>
          {#if folderOf("vodka")}<span class="chip chip-ok">Encontrado neste PC</span>{/if}
        </span>
      </label>

      <label class="target-option" class:selected={selectedTarget === "victory"}>
        <input
          type="radio"
          name="gta6-export-target"
          value="victory"
          checked={selectedTarget === "victory"}
          disabled={actionBusy}
          onchange={() => handleTargetChange("victory")}
        />
        <span class="target-copy">
          <strong>Victory</strong>
          {#if folderOf("victory")}<span class="chip chip-ok">Encontrado neste PC</span>{/if}
        </span>
      </label>
    </div>

    <div class="folder-row">
      <div class="folder-info">
        {#if currentFolder}
          <span class="mono folder-path">{currentFolder}</span>
        {:else}
          <span class="muted">Pasta não encontrada</span>
        {/if}
      </div>
      <button
        type="button"
        class="botao-secundario"
        disabled={actionBusy}
        onclick={handlePickTargetFolder}
      >
        Escolher pasta do {targetLabel(selectedTarget)}
      </button>
    </div>
  </fieldset>

  <section class="cartao step-card" aria-labelledby="ps5-heading">
    <h2 id="ps5-heading">2. Seu save do PS5</h2>
    <div class="source-row">
      {#if sourceName}
        <span class="mono source-name">{sourceName}</span>
        <button type="button" class="botao-secundario" disabled={actionBusy} onclick={handlePickSource}>
          Trocar arquivo
        </button>
      {:else}
        <button type="button" class="botao-secundario" disabled={actionBusy} onclick={handlePickSource}>
          Escolher zip
        </button>
      {/if}
    </div>
    <p class="muted hint">Serve de modelo. Precisa ser da mesma conta e estar descriptografado.</p>

    {#if statusLoaded}
      <KeyFileNotice ready={keysReady} busy={actionBusy} onpick={handlePickKeys} onforget={handleForgetKeys} />
    {/if}
  </section>

  <section class="cartao step-card" aria-labelledby="pick-heading">
    <div class="heading-row">
      <h2 id="pick-heading">3. Escolha os saves</h2>
      <button
        type="button"
        class="botao-secundario compact-button"
        disabled={actionBusy || loading}
        onclick={handleReload}
      >
        Atualizar lista
      </button>
    </div>

    {#if loading}
      <p class="muted">Lendo saves...</p>
    {:else if !statusLoaded}
      <p class="muted">Carregando...</p>
    {:else if !sourceName}
      <p class="muted">Escolha o zip do seu save do PS5 para ver os saves.</p>
    {:else if !keysReady}
      <p class="muted">Escolha o arquivo de chaves para comparar os saves.</p>
    {:else if !currentFolder}
      <p class="muted">Escolha a pasta do {targetLabel(selectedTarget)} para ver os saves do PC.</p>
    {:else if stale}
      <p class="muted">Não deu para ler a lista. Use Atualizar lista para tentar de novo.</p>
    {:else if rows.length === 0}
      <p class="muted">Nenhum save encontrado no PC.</p>
    {:else}
      <ul class="saves-list">
        {#each rows as row (row.slot)}
          {@const selectable = isSelectable(row)}
          <li class="save-item" class:disabled={!selectable}>
            <label class="save-label">
              <input
                type="checkbox"
                checked={selectable && selectedSlots.has(row.slot)}
                disabled={!selectable || actionBusy}
                onchange={() => toggleSlot(row.slot)}
              />
              <span class="save-main">
                <span class="save-title-row">
                  <strong>{row.title || row.slot}</strong>
                  <span class="mono muted">{row.slot}</span>
                  {#if row.status === "older_than_ps5"}
                    <span class="chip chip-warning">O do PS5 é mais novo</span>
                  {:else if row.status === "not_on_ps5"}
                    <span class="chip">Não existe no PS5</span>
                  {:else if row.status === "damaged"}
                    <span class="chip chip-danger">Danificado</span>
                  {/if}
                </span>
                <span class="save-dates">
                  <span><span class="muted">No PC</span> {dateOrDash(row.saved_at)}</span>
                  <span><span class="muted">No PS5</span> {dateOrDash(row.ps5_saved_at)}</span>
                </span>
                {#if row.status === "not_on_ps5"}
                  <span class="muted hint">Crie um save neste espaço no PS5 e exporte de novo.</span>
                {/if}
              </span>
            </label>
          </li>
        {/each}
      </ul>
    {/if}
  </section>

  <div class="acoes convert-bar">
    <p class="muted safety-note">Seus saves do PC não são alterados.</p>
    <button type="button" class="botao-primario" disabled={!canExport} onclick={handleExportClick}>
      Gerar arquivos para o PS5
    </button>
  </div>
</div>

{#if confirmOpen}
  <div class="modal-fundo">
    <div class="modal" role="dialog" aria-modal="true" aria-labelledby="older-modal-title">
      <h2 id="older-modal-title">Trocar progresso mais novo do PS5?</h2>
      <p>
        {olderSelected.length === 1
          ? "Um save marcado tem progresso mais novo no PS5."
          : `${olderSelected.length} saves marcados têm progresso mais novo no PS5.`}
        Se você enviar estes arquivos, o progresso mais novo do PS5 será trocado pelo mais antigo do PC.
      </p>
      <p class="mono muted">{olderSelected.map((r) => r.slot).join(", ")}</p>
      <div class="acoes modal-actions">
        <span class="espaco"></span>
        <button
          type="button"
          class="botao-secundario"
          bind:this={cancelButton}
          disabled={actionBusy}
          onclick={() => (confirmOpen = false)}
        >
          Cancelar
        </button>
        <button type="button" class="botao-primario" disabled={actionBusy} onclick={executeExport}>
          Gerar mesmo assim
        </button>
      </div>
    </div>
  </div>
{/if}

<style>
  .converter-page {
    display: grid;
    gap: 16px;
    max-width: 960px;
  }

  .step-card {
    display: grid;
    gap: 12px;
  }

  .step-card h2,
  .fieldset-legend {
    font-size: 1.1em;
    font-weight: 600;
    margin: 0;
  }

  .target-fieldset {
    margin: 0;
  }

  /* Flutuando, a legenda fica dentro do cartão em vez de cortar a borda. */
  .fieldset-legend {
    float: left;
    width: 100%;
    padding: 0;
  }

  .hint {
    margin: 0;
    font-size: 0.9em;
  }

  .heading-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }

  .compact-button {
    padding: 4px 14px;
  }

  .source-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 10px 14px;
    background: var(--superficie-2);
    border: 1px solid var(--borda);
    border-radius: var(--raio-pequeno);
  }

  /* O botão fica sobre uma superfície da mesma cor dele. */
  .source-row .botao-secundario {
    background: var(--superficie);
  }

  .source-name {
    min-width: 0;
    word-break: break-word;
  }

  .target-options {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(260px, 1fr));
    gap: 10px;
  }

  .target-option {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding: 12px 14px;
    background: var(--superficie-2);
    border: 1px solid var(--borda);
    border-radius: var(--raio-pequeno);
    cursor: pointer;
  }

  .target-option.selected {
    border-color: var(--destaque);
    background: var(--destaque-fundo);
  }

  .target-copy {
    display: grid;
    gap: 2px;
  }

  .chip-ok {
    justify-self: start;
    color: var(--ok);
    border-color: var(--ok);
  }

  .chip-warning {
    color: var(--aviso);
    border-color: var(--aviso);
  }

  .chip-danger {
    color: var(--alerta);
    border-color: var(--alerta);
  }

  .folder-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }

  .folder-info {
    min-width: 0;
    flex: 1;
  }

  .folder-path {
    word-break: break-all;
  }

  .saves-list {
    list-style: none;
    padding: 0;
    margin: 0;
    display: grid;
    gap: 8px;
  }

  .save-item {
    background: var(--superficie-2);
    border: 1px solid var(--borda);
    border-radius: var(--raio-pequeno);
    padding: 10px 14px;
  }

  /* O motivo continua legível: só o save em si fica apagado. */
  .save-item.disabled :is(input, strong, .save-dates) {
    opacity: 0.55;
  }

  .save-label {
    display: flex;
    align-items: flex-start;
    gap: 12px;
    cursor: pointer;
  }

  .save-item.disabled .save-label {
    cursor: not-allowed;
  }

  .save-label input {
    margin: 0;
    margin-top: 4px;
  }

  .save-main {
    display: grid;
    grid-template-columns: 1fr auto;
    gap: 4px 20px;
    flex: 1;
    min-width: 0;
  }

  .save-main > .hint {
    grid-column: 1 / -1;
  }

  .save-dates {
    font-variant-numeric: tabular-nums;
  }

  @media (max-width: 960px) {
    .save-main {
      grid-template-columns: 1fr;
    }
  }

  .save-title-row,
  .save-dates {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px 20px;
  }

  .save-title-row {
    gap: 8px 12px;
  }

  .convert-bar {
    justify-content: space-between;
  }

  .safety-note {
    margin: 0;
    flex: 1;
  }

  .error-text {
    color: var(--alerta);
    margin: 0;
  }

  .status-ok {
    border-color: var(--ok);
  }

  .status-ok p {
    margin: 0 0 4px;
  }

  .modal-actions {
    margin-top: 18px;
  }
</style>
