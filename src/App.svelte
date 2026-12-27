<script lang="ts">
  import Logo from "./components/Logo.svelte";
  import Home from "./screens/Home.svelte";
  import Restore from "./screens/Restore.svelte";
  import ConvertSave from "./screens/ConvertSave.svelte";
  import About from "./screens/About.svelte";
  import Settings from "./screens/Settings.svelte";
  import SetupWizard from "./screens/SetupWizard.svelte";

  import UpdateNotice from "./components/UpdateNotice.svelte";
  import { checkForUpdate } from "./lib/update";
  import type { Update } from "@tauri-apps/plugin-updater";
  import { api } from "./lib/api";
  import { applyTheme } from "./lib/theme";

  type Screen = "home" | "restore" | "convert" | "settings" | "about";

  let wizardOpen = $state(false);

  applyTheme("gamer");
  $effect(() => {
    api
      .getSettings()
      .then((s) => {
        applyTheme(s?.theme ?? "gamer");
        // Só some depois de concluir ou pular (fechar no meio mostra de novo).
        wizardOpen = s?.wizard_done === false;
      })
      .catch(() => {});
  });
  let screen = $state<Screen>("home");

  // No app instalado: procura versão nova 30 s depois de abrir e depois a cada 6 h.
  let update = $state<Update | null>(null);
  $effect(() => {
    if (import.meta.env.DEV) return;
    const check = async () => {
      update = (await checkForUpdate()).update ?? update;
    };
    const first = setTimeout(check, 30_000);
    const repeat = setInterval(check, 6 * 60 * 60 * 1000);
    return () => {
      clearTimeout(first);
      clearInterval(repeat);
    };
  });

  const menu: { id: Screen; text: string; icon: string }[] = [
    { id: "home", text: "Início", icon: "🏠" },
    { id: "restore", text: "Restaurar", icon: "↩️" },
    { id: "convert", text: "Converter save", icon: "🔄" },
    { id: "settings", text: "Configurações", icon: "⚙️" },
    { id: "about", text: "Sobre", icon: "ℹ️" },
  ];
</script>

{#if wizardOpen}
  <SetupWizard onfinish={() => (wizardOpen = false)} />
{:else}
<div class="app">
  <nav class="sidebar" aria-label="Menu principal">
    <h1 class="brand"><Logo size={26} /><span>Saves<span class="gg">GG</span></span></h1>
    <ul>
      {#each menu as m (m.id)}
        <li>
          <button type="button" class:active={screen === m.id} aria-current={screen === m.id ? "page" : undefined}
            onclick={() => (screen = m.id)}>
            <span aria-hidden="true">{m.icon}</span> {m.text}
          </button>
        </li>
      {/each}
    </ul>
  </nav>
  <main class="content">
    {#if update}<UpdateNotice {update} />{/if}
    {#if screen === "home"}
      <Home />
    {:else if screen === "restore"}
      <Restore />
    {:else if screen === "convert"}
      <ConvertSave />
    {:else if screen === "settings"}
      <Settings />
    {:else}
      <About />
    {/if}
  </main>
</div>
{/if}

<style>
  .app {
    display: grid;
    grid-template-columns: 220px 1fr;
    min-height: 100vh;
  }
  .sidebar {
    background: var(--surface);
    border-right: 1px solid var(--border);
    padding: 20px 14px;
  }
  .brand {
    display: flex;
    align-items: center;
    gap: 10px;
    font-size: 1.2em;
    margin: 0 8px 24px;
  }
  .gg {
    color: var(--brand);
  }
  .sidebar ul {
    list-style: none;
    padding: 0;
    margin: 0;
    display: grid;
    gap: 4px;
  }
  .sidebar button {
    width: 100%;
    text-align: left;
    background: none;
    border: 0;
    color: var(--text-muted);
    padding: 10px 12px;
    border-radius: var(--radius-small);
  }
  .sidebar button:hover {
    background: var(--surface-2);
    color: var(--text);
  }
  .sidebar button.active {
    background: var(--accent-bg);
    color: var(--accent);
  }
  .content {
    padding: 28px 32px;
    max-width: 1200px;
  }
</style>
