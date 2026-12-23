<script lang="ts">
  import { api, errorMessage } from "../lib/api";
  import { formatDateTime } from "../lib/format";
  import type {
    Gta6ConversionView,
    Gta6Inspection,
    Gta6SaveView,
    Gta6Target,
    Gta6TargetView,
    Gta6UndoPreview,
  } from "../lib/types";

  let statusLoaded = $state(false);
  let keysReady = $state(false);
  let targets = $state<Gta6TargetView[]>([]);
  let conversions = $state<Gta6ConversionView[]>([]);

  let selectedTarget = $state<Gta6Target>("vodka");
  let inspection = $state<Gta6Inspection | null>(null);
  let selectedSlots = $state<Set<string>>(new Set());
  // A lista na tela é de outro destino ou de outras chaves: não vale para converter.
  let stale = $state(false);

  let error = $state<string | null>(null);
  let successMessage = $state<string | null>(null);
  let actionBusy = $state(false);

  // Controla respostas fora de ordem ao trocar destino ou inspecionar de novo.
  let inspectSeq = 0;
  let activeInspectSeq = $state<number | null>(null);
  const inspecting = $derived(activeInspectSeq !== null);

  let confirmReplaceOpen = $state(false);
  let undoModal = $state<{ conversion: Gta6ConversionView; preview: Gta6UndoPreview } | null>(null);

  let replaceCancelButton = $state<HTMLButtonElement | null>(null);
  let undoCancelButton = $state<HTMLButtonElement | null>(null);

  const currentTargetFolder = $derived(folderOf(selectedTarget));

  const selectedSaves = $derived<Gta6SaveView[]>(
    inspection ? inspection.saves.filter((s) => !s.damaged && selectedSlots.has(s.slot)) : [],
  );
  const selectedCount = $derived(selectedSaves.length);
  const replacingSaves = $derived(selectedSaves.filter((s) => s.replaces));

  const convertLabel = $derived(
    selectedCount === 1 ? "Converter 1 save" : `Converter ${selectedCount} saves`,
  );

  const canConvert = $derived(
    statusLoaded &&
      keysReady &&
      selectedCount > 0 &&
      !stale &&
      !actionBusy &&
      !inspecting &&
      (selectedTarget === "victory" || currentTargetFolder !== null),
  );

  function folderOf(target: Gta6Target): string | null {
    return targets.find((t) => t.target === target)?.folder ?? null;
  }

  function targetLabel(target: Gta6Target): string {
    return target === "vodka" ? "VODKA" : "Victory";
  }

  function applyInspection(next: Gta6Inspection | null, preserveSelection: boolean) {
    const previous = selectedSlots;
    stale = false;
    inspection = next;
    if (!next) {
      selectedSlots = new Set();
      return;
    }
    const validSaves = next.saves.filter((s) => !s.damaged);
    if (preserveSelection && previous.size > 0) {
      const kept = validSaves.filter((s) => previous.has(s.slot)).map((s) => s.slot);
      selectedSlots = new Set(kept);
    } else {
      selectedSlots = new Set(validSaves.map((s) => s.slot));
    }
  }

  async function loadStatus() {
    try {
      const status = await api.gta6Status();
      keysReady = status.keys_ready;
      targets = status.targets;
      conversions = status.conversions;
      statusLoaded = true;
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function refreshInspection(target: Gta6Target, preserveSelection: boolean) {
    const seq = ++inspectSeq;
    activeInspectSeq = seq;
    stale = true;
    try {
      const result = await api.gta6Inspect(target);
      if (seq !== inspectSeq) return;
      applyInspection(result, preserveSelection);
    } catch (e) {
      if (seq !== inspectSeq) return;
      error = errorMessage(e);
    } finally {
      if (activeInspectSeq === seq) activeInspectSeq = null;
    }
  }

  $effect(() => {
    loadStatus();
  });

  $effect(() => {
    if (confirmReplaceOpen) {
      replaceCancelButton?.focus();
    }
  });

  $effect(() => {
    if (undoModal) {
      undoCancelButton?.focus();
    }
  });

  async function handlePickSource(folder: boolean) {
    error = null;
    successMessage = null;
    const seq = ++inspectSeq;
    activeInspectSeq = seq;
    actionBusy = true;
    try {
      const result = await api.gta6PickSource(selectedTarget, folder);
      if (seq !== inspectSeq) return;
      if (result === null) return;
      applyInspection(result, false);
    } catch (e) {
      if (seq !== inspectSeq) return;
      error = errorMessage(e);
    } finally {
      actionBusy = false;
      if (activeInspectSeq === seq) activeInspectSeq = null;
    }
    // Cancelou ou falhou no meio de uma conferência: refaz a da origem anterior.
    if (stale && seq === inspectSeq) await refreshInspection(selectedTarget, true);
  }

  async function handlePickKeys() {
    error = null;
    actionBusy = true;
    try {
      const saved = await api.gta6PickKeys();
      if (!saved) return;
      await loadStatus();
      if (inspection) {
        await refreshInspection(selectedTarget, true);
      }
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
      if (inspection) {
        await refreshInspection(selectedTarget, true);
      }
    } catch (e) {
      error = errorMessage(e);
    } finally {
      actionBusy = false;
    }
  }

  function handleTargetChange(nextTarget: Gta6Target) {
    if (nextTarget === selectedTarget) return;
    selectedTarget = nextTarget;
    error = null;
    successMessage = null;
    if (inspection) {
      refreshInspection(nextTarget, true);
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
      if (inspection) {
        await refreshInspection(selectedTarget, true);
      }
    } catch (e) {
      error = errorMessage(e);
    } finally {
      actionBusy = false;
    }
  }

  function toggleSlot(slot: string) {
    const next = new Set(selectedSlots);
    if (next.has(slot)) next.delete(slot);
    else next.add(slot);
    selectedSlots = next;
  }

  function handleConvertClick() {
    if (!canConvert) return;
    error = null;
    successMessage = null;
    if (selectedTarget === "vodka" && replacingSaves.length > 0) {
      confirmReplaceOpen = true;
      return;
    }
    executeConvert();
  }

  async function executeConvert() {
    confirmReplaceOpen = false;
    const target = selectedTarget;
    const slots = selectedSaves.map((s) => s.slot);
    if (slots.length === 0) return;

    error = null;
    successMessage = null;
    actionBusy = true;
    try {
      const result = await api.gta6Convert(target, slots);
      if (result === null) return;
      if (target === "vodka") {
        const count = result.converted.length;
        successMessage =
          count === 1
            ? "1 save convertido. Abra o jogo no VODKA e carregue o save."
            : `${count} saves convertidos. Abra o jogo no VODKA e carregue o save.`;
      } else {
        successMessage = `Zip ${result.zip_name ?? ""} criado. No jogo, aperte F1 e escolha IMPORT SAVE.`;
      }
      await loadStatus();
      if (inspection) {
        await refreshInspection(target, false);
      }
    } catch (e) {
      error = errorMessage(e);
    } finally {
      actionBusy = false;
    }
  }

  async function handleOpenUndo(conversion: Gta6ConversionView) {
    error = null;
    actionBusy = true;
    try {
      const preview = await api.gta6UndoPreview(conversion.id);
      undoModal = { conversion, preview };
    } catch (e) {
      error = errorMessage(e);
    } finally {
      actionBusy = false;
    }
  }

  async function handleConfirmUndo() {
    if (!undoModal) return;
    const id = undoModal.conversion.id;
    error = null;
    successMessage = null;
    actionBusy = true;
    try {
      await api.gta6Undo(id);
      undoModal = null;
      await loadStatus();
      if (inspection) {
        await refreshInspection(selectedTarget, true);
      }
    } catch (e) {
      error = errorMessage(e);
    } finally {
      actionBusy = false;
    }
  }

  function handleWindowKeydown(event: KeyboardEvent) {
    if (event.key !== "Escape" || actionBusy) return;
    if (confirmReplaceOpen) {
      confirmReplaceOpen = false;
    } else if (undoModal) {
      undoModal = null;
    }
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} />

<div class="converter-page">
  <header class="page-header">
    <h1>Converter save</h1>
    <p class="muted">Leve seu progresso do GTA 6 do PS5 para o PC.</p>
  </header>

  {#if error}
    <p class="error-text" role="alert">{error}</p>
  {/if}

  {#if successMessage}
    <div class="cartao status-ok" role="status">
      {successMessage}
    </div>
  {/if}

  <section class="cartao step-card" aria-labelledby="source-heading">
    <h2 id="source-heading">1. Save do PS5</h2>
    <div class="acoes">
      <button
        type="button"
        class="botao-secundario"
        disabled={actionBusy}
        onclick={() => handlePickSource(false)}
      >
        Escolher zip
      </button>
      <button
        type="button"
        class="botao-secundario"
        disabled={actionBusy}
        onclick={() => handlePickSource(true)}
      >
        Escolher pasta
      </button>
      {#if inspection}
        <span class="mono source-name">{inspection.source_name}</span>
      {/if}
    </div>
    <p class="muted hint">
      O zip precisa estar descriptografado, como o que o GarlicTransfer exporta.
    </p>

    {#if statusLoaded && !keysReady}
      <div class="notice-box">
        <p>
          A conversão precisa do arquivo de chaves <span class="mono">gta6_save_tool.py</span>. O
          SavesGG não fornece esse arquivo, apenas lê e guarda as chaves neste PC.
        </p>
        <div class="acoes">
          <button
            type="button"
            class="botao-secundario"
            disabled={actionBusy}
            onclick={handlePickKeys}
          >
            Escolher arquivo de chaves
          </button>
        </div>
      </div>
    {:else if statusLoaded && keysReady}
      <div class="keys-row">
        <span class="muted">Chaves guardadas neste PC</span>
        <button
          type="button"
          class="botao-secundario compact-button"
          disabled={actionBusy}
          onclick={handleForgetKeys}
        >
          Esquecer
        </button>
      </div>
    {/if}
  </section>

  <section class="cartao step-card" aria-labelledby="saves-heading">
    <h2 id="saves-heading">2. Escolha os saves</h2>

    {#if inspecting}
      <p class="muted" role="status">Lendo saves...</p>
    {:else if !inspection}
      <p class="muted">Escolha um zip ou pasta do PS5 para ver os saves disponíveis.</p>
    {:else}
      {#if inspection.notes.length > 0}
        <ul class="notes-list">
          {#each inspection.notes as note (note)}
            <li class="muted">{note}</li>
          {/each}
        </ul>
      {/if}

      {#if inspection.saves.length === 0}
        <p class="muted">Nenhum save encontrado nesta origem.</p>
      {:else}
        <ul class="saves-list">
          {#each inspection.saves as save (save.slot)}
            <li class="save-item" class:damaged={save.damaged}>
              <label class="save-label">
                <input
                  type="checkbox"
                  checked={!save.damaged && selectedSlots.has(save.slot)}
                  disabled={save.damaged || actionBusy}
                  onchange={() => toggleSlot(save.slot)}
                />
                <span class="save-main">
                  <span class="save-title-row">
                    <strong>{save.title}</strong>
                    <span class="mono muted">{save.slot}</span>
                    <span class="muted">{formatDateTime(save.saved_at)}</span>
                  </span>
                  <span class="save-chips">
                    {#if save.autosave}
                      <span class="chip">Automático</span>
                    {/if}
                    {#if save.replaces}
                      <span class="chip chip-warning">Substitui um save do PC</span>
                    {/if}
                    {#if save.damaged}
                      <span class="chip chip-danger">Danificado</span>
                    {/if}
                  </span>
                </span>
              </label>
            </li>
          {/each}
        </ul>
      {/if}
    {/if}
  </section>

  <fieldset class="cartao step-card target-fieldset">
    <legend class="fieldset-legend">3. Para onde vai</legend>
    <div class="target-options">
      <label class="target-option" class:selected={selectedTarget === "vodka"}>
        <input
          type="radio"
          name="gta6-target"
          value="vodka"
          checked={selectedTarget === "vodka"}
          disabled={actionBusy}
          onchange={() => handleTargetChange("vodka")}
        />
        <span class="target-copy">
          <strong>VODKA</strong>
          {#if folderOf("vodka")}<span class="chip chip-ok">Encontrado neste PC</span>{/if}
          <span class="muted">Grava direto na pasta do jogo</span>
        </span>
      </label>

      <label class="target-option" class:selected={selectedTarget === "victory"}>
        <input
          type="radio"
          name="gta6-target"
          value="victory"
          checked={selectedTarget === "victory"}
          disabled={actionBusy}
          onchange={() => handleTargetChange("victory")}
        />
        <span class="target-copy">
          <strong>Victory</strong>
          {#if folderOf("victory")}<span class="chip chip-ok">Encontrado neste PC</span>{/if}
          <span class="muted">Gera um zip para importar no jogo com F1</span>
        </span>
      </label>
    </div>

    <div class="folder-row">
      <div class="folder-info">
        {#if currentTargetFolder}
          <span class="mono folder-path">{currentTargetFolder}</span>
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

  <div class="acoes convert-bar">
    <p class="muted safety-note">Antes de gravar, guardamos uma cópia dos saves atuais. Você pode desfazer depois.</p>
    <button
      type="button"
      class="botao-primario"
      disabled={!canConvert}
      onclick={handleConvertClick}
    >
      {convertLabel}
    </button>
  </div>

  {#if conversions.length > 0}
    <section class="cartao step-card" aria-labelledby="history-heading">
      <h2 id="history-heading">Conversões feitas</h2>
      <ul class="history-list">
        {#each conversions as conv (conv.id)}
          <li class="history-item">
            <span>{formatDateTime(conv.created_at)}</span>
            <span class="chip">{targetLabel(conv.target)}</span>
            <span class="mono muted">{conv.slots.join(", ")}</span>
            <span class="espaco"></span>
            <button
              type="button"
              class="botao-secundario compact-button"
              disabled={actionBusy}
              onclick={() => handleOpenUndo(conv)}
            >
              Desfazer
            </button>
          </li>
        {/each}
      </ul>
    </section>
  {/if}
</div>

{#if confirmReplaceOpen}
  <div class="modal-fundo">
    <div
      class="modal"
      role="dialog"
      aria-modal="true"
      aria-labelledby="replace-modal-title"
    >
      <h2 id="replace-modal-title">Substituir saves no PC?</h2>
      <p>
        {replacingSaves.length === 1
          ? "Um save que está no PC será substituído."
          : `${replacingSaves.length} saves que estão no PC serão substituídos.`}
        Uma cópia é guardada antes e você pode desfazer depois.
      </p>
      <p class="mono muted">{replacingSaves.map((s) => s.slot).join(", ")}</p>
      <div class="acoes modal-actions">
        <span class="espaco"></span>
        <button
          type="button"
          class="botao-secundario"
          bind:this={replaceCancelButton}
          disabled={actionBusy}
          onclick={() => (confirmReplaceOpen = false)}
        >
          Cancelar
        </button>
        <button
          type="button"
          class="botao-primario"
          disabled={actionBusy}
          onclick={executeConvert}
        >
          Substituir e converter
        </button>
      </div>
    </div>
  </div>
{/if}

{#if undoModal}
  <div class="modal-fundo">
    <div
      class="modal"
      role="dialog"
      aria-modal="true"
      aria-labelledby="undo-modal-title"
    >
      <h2 id="undo-modal-title">Desfazer conversão?</h2>

      {#if undoModal.preview.changed.length > 0}
        <div class="notice-box">
          <p>
            Saves jogados depois da conversão:
            <span class="mono">{undoModal.preview.changed.join(", ")}</span>. O progresso novo sai
            do jogo, mas fica guardado numa cópia.
          </p>
        </div>
      {/if}

      {#if undoModal.preview.removed.length > 0}
        <p>
          Saves que serão retirados do jogo:
          <span class="mono">{undoModal.preview.removed.join(", ")}</span>.
        </p>
      {/if}

      {#if undoModal.preview.changed.length === 0 && undoModal.preview.removed.length === 0}
        <p>Os saves voltam ao estado anterior à conversão.</p>
      {/if}

      <div class="acoes modal-actions">
        <span class="espaco"></span>
        <button
          type="button"
          class="botao-secundario"
          bind:this={undoCancelButton}
          disabled={actionBusy}
          onclick={() => (undoModal = null)}
        >
          Cancelar
        </button>
        <button
          type="button"
          class="botao-perigo"
          disabled={actionBusy}
          onclick={handleConfirmUndo}
        >
          Desfazer conversão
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

  .page-header h1 {
    margin-bottom: 4px;
  }

  .page-header p {
    margin: 0;
  }

  .step-card {
    display: grid;
    gap: 12px;
  }

  .step-card h2,
  .fieldset-legend {
    font-size: 1.1em;
    font-weight: 600;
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

  .source-name {
    word-break: break-word;
  }

  .notice-box {
    background: var(--superficie-2);
    border: 1px solid var(--aviso);
    border-radius: var(--raio-pequeno);
    padding: 12px 14px;
    display: grid;
    gap: 10px;
  }

  .notice-box p {
    margin: 0;
  }

  .keys-row {
    display: flex;
    align-items: center;
    gap: 12px;
    font-size: 0.9em;
  }

  .compact-button {
    padding: 4px 14px;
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

  .notes-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    gap: 4px;
  }

  .saves-list,
  .history-list {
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

  .save-item.damaged {
    opacity: 0.65;
  }

  .save-label {
    display: flex;
    align-items: flex-start;
    gap: 12px;
    cursor: pointer;
  }

  .save-item.damaged .save-label {
    cursor: not-allowed;
  }

  .save-main {
    display: grid;
    gap: 6px;
    flex: 1;
    min-width: 0;
  }

  .save-title-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 12px;
  }

  .save-chips {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .chip-warning {
    color: var(--aviso);
    border-color: var(--aviso);
  }

  .chip-danger {
    color: var(--alerta);
    border-color: var(--alerta);
  }

  .convert-bar {
    justify-content: space-between;
  }

  .safety-note {
    margin: 0;
    flex: 1;
  }

  .chip-ok {
    justify-self: start;
    color: var(--ok);
    border-color: var(--ok);
  }

  .history-item {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px;
    padding: 8px 0;
    border-bottom: 1px solid var(--borda);
  }

  .history-item:last-child {
    border-bottom: 0;
    padding-bottom: 0;
  }

  .error-text {
    color: var(--alerta);
    margin: 0;
  }

  .status-ok {
    border-color: var(--ok);
  }

  .modal-actions {
    margin-top: 18px;
  }
</style>
