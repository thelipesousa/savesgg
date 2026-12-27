<script lang="ts">
  import { api, errorMessage } from "../lib/api";
  import type { Destination, CloudStatus } from "../lib/types";

  interface Props {
    destinations: Destination[];
    status: CloudStatus[];
    /** Chamado depois de entrar ou sair, para quem usa recarregar os destinos. */
    onchanged: () => void;
  }
  let { destinations, status, onchanged }: Props = $props();

  let available = $state<boolean | null>(null);
  let signingIn = $state(false);
  let error = $state<string | null>(null);

  $effect(() => {
    api
      .cloudLoginAvailable()
      .then((d) => (available = !!d?.gdrive))
      .catch(() => (available = false));
  });

  const accounts = $derived(destinations.filter((d) => d.kind.type === "cloud"));

  function statusOf(id: string): CloudStatus | undefined {
    return status.find((s) => s.destination_id === id);
  }

  /** "Google Drive (ana@gmail.com)" → "ana@gmail.com". */
  function emailOf(d: Destination): string {
    return d.label.match(/\(([^)]+)\)\s*$/)?.[1] ?? d.label;
  }

  function statusText(s: CloudStatus | undefined): string {
    if (!s) return "Verificando…";
    if (s.needs_login) return "Entre de novo na conta para continuar enviando.";
    if (s.uploading) return "Enviando…";
    if (s.error) return `Não deu para enviar: ${s.error}`;
    if (s.pending === 1) return "1 versão esperando envio";
    if (s.pending > 1) return `${s.pending} versões esperando envio`;
    return "Tudo enviado";
  }

  async function signIn() {
    error = null;
    signingIn = true;
    try {
      await api.cloudSignIn("gdrive");
      onchanged();
    } catch (e) {
      error = errorMessage(e);
    } finally {
      signingIn = false;
    }
  }

  async function cancel() {
    try {
      await api.cancelCloudLogin();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function signOut(d: Destination) {
    const email = emailOf(d);
    if (!confirm(`Sair de ${email}? Os backups na nuvem continuam lá.`)) return;
    error = null;
    try {
      await api.cloudSignOut(d.id);
      onchanged();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function uploadNow() {
    try {
      await api.uploadNow();
    } catch (e) {
      error = errorMessage(e);
    }
  }
</script>

<div class="accounts">
  {#each accounts as d (d.id)}
    {@const s = statusOf(d.id)}
    <div class="account">
      <span class="icon" aria-hidden="true">☁️</span>
      <span class="info">
        <strong>{d.label}</strong>
        <span class:warning={s?.needs_login || !!s?.error} class="muted">{statusText(s)}</span>
      </span>
      {#if s?.needs_login}
        <button type="button" class="secondary-button" onclick={signIn} disabled={signingIn || !available}>
          Entrar de novo
        </button>
      {:else}
        <button type="button" class="secondary-button" onclick={uploadNow} disabled={!s?.pending}>
          Enviar agora
        </button>
      {/if}
      <button type="button" class="secondary-button" aria-label={`Sair de ${emailOf(d)}`} onclick={() => signOut(d)}>
        Sair
      </button>
    </div>
  {/each}

  {#if signingIn}
    <div class="actions">
      <p class="muted" role="status">Termine o login no navegador…</p>
      <button type="button" class="secondary-button" onclick={cancel}>Cancelar</button>
    </div>
  {/if}
  <div class="actions">
    <button type="button" class="secondary-button" onclick={signIn} disabled={signingIn || available !== true}>
      Entrar com Google (Drive)
    </button>
  </div>
  {#if available === false}
    <p class="muted">Login na nuvem indisponível nesta versão</p>
  {/if}
  {#if error}<p class="error" role="alert">{error}</p>{/if}
</div>

<style>
  .accounts {
    display: grid;
    gap: 10px;
  }
  .account {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .info {
    display: grid;
    flex: 1;
  }
  .actions {
    display: flex;
    gap: 10px;
  }
  .warning {
    color: var(--warning);
  }
  .error {
    color: var(--danger);
  }
</style>
