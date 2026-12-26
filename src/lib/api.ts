import { invoke } from "@tauri-apps/api/core";
import type {
  BackupResultView,
  Destination,
  GameSnapshotsView,
  GameView,
  IgnoredView,
  LoteItemView,
  RestorePlan,
  RestoreReport,
  SettingsView,
  AutoStatusView,
  Gta6ExportResult,
  Gta6ExportRow,
  Gta6Inspection,
  Gta6Result,
  Gta6Status,
  Gta6Target,
  Gta6TargetView,
  Gta6UndoPreview,
} from "./types";

export const api = {
  scan: () => invoke<GameView[]>("scan"),
  cachedScan: () => invoke<GameView[] | null>("cached_scan"),
  listDestinations: () => invoke<Destination[]>("list_destinations_cmd"),
  addCustomFolder: () => invoke<Destination | null>("add_custom_folder"),
  pickFolder: () => invoke<string | null>("pick_folder"),
  backupNow: (gameIds: string[], destinationIds: string[]) =>
    invoke<BackupResultView[]>("backup_now", { gameIds, destinationIds }),
  listSnapshots: (destinationId: string) =>
    invoke<GameSnapshotsView[]>("list_snapshots", { destinationId }),
  planRestore: (destinationId: string, gameId: string, stem: string) =>
    invoke<RestorePlan>("plan_restore", { destinationId, gameId, stem }),
  applyRestore: (destinationId: string, gameId: string, stem: string, overrides: Record<string, string>) =>
    invoke<RestoreReport>("apply_restore", { destinationId, gameId, stem, overrides }),
  confirmHeuristic: (gameId: string, keep: boolean) =>
    invoke<void>("confirm_heuristic", { gameId, keep }),
  appVersion: () => invoke<string>("app_version"),
  modoPortatil: () => invoke<boolean>("modo_portatil"),
  abrirPaginaDownload: () => invoke<void>("abrir_pagina_download"),
  getSettings: () => invoke<SettingsView>("get_settings"),
  setAutoDestinations: (ids: string[]) => invoke<void>("set_auto_destinations", { ids }),
  setAutostart: (enabled: boolean) => invoke<void>("set_autostart", { enabled }),
  setPaused: (paused: boolean) => invoke<void>("set_paused", { paused }),
  autoStatus: () => invoke<AutoStatusView>("auto_status"),
  setTheme: (theme: string) => invoke<void>("set_theme", { theme }),
  setGameView: (view: string) => invoke<void>("set_game_view", { view }),
  completeWizard: () => invoke<void>("complete_wizard"),
  openBackupFolder: () => invoke<Destination | null>("open_backup_folder"),
  setPinned: (destinationId: string, gameId: string, stem: string, pinned: boolean) =>
    invoke<void>("set_pinned_cmd", { destinationId, gameId, stem, pinned }),
  setKeepVersions: (n: number) => invoke<void>("set_keep_versions", { n }),
  setGameKeep: (gameId: string, n: number | null) => invoke<void>("set_game_keep", { gameId, n }),
  addManualGame: (name: string) => invoke<GameView[] | null>("add_manual_game", { name }),
  removeManualGame: (gameId: string) => invoke<GameView[]>("remove_manual_game", { gameId }),
  ignoredGames: () => invoke<IgnoredView[]>("ignored_games"),
  openLogsFolder: () => invoke<void>("open_logs_folder"),
  loginNuvemDisponivel: () => invoke<{ gdrive: boolean }>("login_nuvem_disponivel"),
  entrarNuvem: (provedor: "gdrive") => invoke<Destination>("entrar_nuvem", { provedor }),
  cancelarLogin: () => invoke<void>("cancelar_login"),
  sairNuvem: (destinationId: string) => invoke<void>("sair_nuvem", { destinationId }),
  enviarAgora: () => invoke<void>("enviar_agora"),
  atualizarDaNuvem: (destinationId: string) => invoke<number>("atualizar_da_nuvem_cmd", { destinationId }),
  restoreMany: (destinationId: string, gameIds: string[]) =>
    invoke<LoteItemView[]>("restore_many", { destinationId, gameIds }),
  copyAllTo: (destinationId: string) => invoke<BackupResultView[]>("copy_all_to", { destinationId }),
  gta6Status: () => invoke<Gta6Status>("gta6_status"),
  /** Abre o seletor do Windows; null se o usuário cancelar. */
  gta6PickSource: (target: Gta6Target, folder: boolean) =>
    invoke<Gta6Inspection | null>("gta6_pick_source", { target, folder }),
  /** Confere de novo a origem já escolhida (depois de trocar destino ou chaves). */
  gta6Inspect: (target: Gta6Target) => invoke<Gta6Inspection | null>("gta6_inspect", { target }),
  /** true quando as chaves foram guardadas; false se o usuário cancelar. */
  gta6PickKeys: () => invoke<boolean>("gta6_pick_keys"),
  gta6ForgetKeys: () => invoke<void>("gta6_forget_keys"),
  gta6PickTargetFolder: (target: Gta6Target) =>
    invoke<Gta6TargetView | null>("gta6_pick_target_folder", { target }),
  /** No Victory abre o "Salvar como"; null se o usuário cancelar. */
  gta6Convert: (target: Gta6Target, slots: string[]) =>
    invoke<Gta6Result | null>("gta6_convert", { target, slots }),
  /** Compara os saves do PC com os do zip do PS5 já escolhido. */
  gta6ExportPreview: (target: Gta6Target) => invoke<Gta6ExportRow[]>("gta6_export_preview", { target }),
  /** Pede uma pasta e grava um zip por save; null se o usuário cancelar. */
  gta6Export: (target: Gta6Target, slots: string[], allowOlder: boolean) =>
    invoke<Gta6ExportResult | null>("gta6_export", { target, slots, allowOlder }),
  gta6UndoPreview: (id: string) => invoke<Gta6UndoPreview>("gta6_undo_preview", { id }),
  gta6Undo: (id: string) => invoke<void>("gta6_undo", { id }),
};

/** Mensagem de erro amigável a partir do que o comando devolveu. */
export function errorMessage(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : "Algo deu errado.";
}
