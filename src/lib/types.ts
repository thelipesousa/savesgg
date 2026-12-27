// Espelho dos tipos enviados pelos comandos Tauri (src-tauri/src/views.rs e src-tauri/src/commands).

export type Store = "steam" | "epic" | "gog" | "xbox" | "emulador" | "sem_loja";
export type Source = "manifest" | "emulator" | "heuristic" | "manual";
export type Priority = "high" | "medium" | "low";

export interface GameView {
  id: string;
  name: string;
  store: Store;
  source: Source;
  priority: Priority;
  protections: string[];
  files: number;
  total_bytes: number;
  last_backup: string | null;
  save_roots: string[];
  large: boolean;
  confirmed: boolean;
  cover_url: string | null;
  last_played?: string | null;
}

export type DestinationKind =
  | { type: "synced_folder"; provider: "one_drive" | "google_drive" | "dropbox" }
  | { type: "removable_drive" }
  | { type: "local_folder" }
  | { type: "cloud"; provider: "gdrive" };

export interface Destination {
  id: string;
  label: string;
  kind: DestinationKind;
  root: string;
  available: boolean;
  free_bytes: number | null;
  has_backup: boolean;
  client_running?: boolean | null;
}

export interface BackupResultView {
  game_id: string;
  destination_id: string;
  status: "created" | "unchanged" | "error";
  message: string | null;
}

export interface SnapshotView {
  stem: string;
  created: string;
  pinned: boolean;
  total_bytes: number;
  safety: boolean;
}

export interface GameSnapshotsView {
  game_id: string;
  game_name: string;
  snapshots: SnapshotView[];
  keep?: number | null;
}

export interface RestoreItem {
  zip_path: string;
  template: string;
  target: string | null;
  exists: boolean;
  existing_modified: string | null;
}

export interface RestorePlan {
  game_id: string;
  game_name: string;
  stem: string;
  items: RestoreItem[];
  unresolved: number;
  conflicts: number;
}

export interface RestoreReport {
  restored: number;
  safety_snapshot: { stem: string } | null;
}

export interface SettingsView {
  auto_destinations: string[];
  autostart: boolean;
  auto_paused: boolean;
  keep_versions: number;
  theme: string;
  game_view: "lista" | "grade";
  wizard_done: boolean;
  /** Rodando do pendrive (versão portable). */
  portable?: boolean;
}

export interface AutoStatusView {
  paused: boolean;
  running: string[];
  waiting: number;
  pending: number;
  last_backup: string | null;
  at_risk: number;
  copying: boolean;
  /** Primeira busca de jogos em andamento (ao abrir o app). */
  scanning?: boolean;
  last_error: string | null;
  cloud?: CloudStatus[];
}

export interface CloudStatus {
  destination_id: string;
  pending: number;
  uploading: boolean;
  error: string | null;
  needs_login: boolean;
}

export type BatchResult =
  | { type: "restored"; files: number; safety: string | null }
  | { type: "needs_folder"; missing: number }
  | { type: "error"; message: string };

export interface BatchItemView {
  game_id: string;
  game_name: string;
  result: BatchResult;
}

export interface IgnoredView {
  id: string;
  name: string;
}

/** Conversor do GTA 6: programas do PC que recebem o save. */
export type Gta6Target = "vodka" | "victory";

export interface Gta6SaveView {
  /** SARC0000 */
  slot: string;
  title: string;
  /** ISO */
  saved_at: string;
  autosave: boolean;
  /** Já existe um save neste espaço no PC: será substituído. */
  replaces: boolean;
  /** Não passou na conferência: não dá para converter. */
  damaged: boolean;
}

export interface Gta6Inspection {
  /** Só o nome do arquivo ou da pasta escolhida. */
  source_name: string;
  saves: Gta6SaveView[];
  /** Avisos prontos para mostrar, em português. */
  notes: string[];
}

export interface Gta6TargetView {
  target: Gta6Target;
  /** Pasta de saves achada ou escolhida; null se não achou. */
  folder: string | null;
}

export interface Gta6ConversionView {
  id: string;
  created_at: string;
  target: Gta6Target;
  slots: string[];
}

export interface Gta6Status {
  keys_ready: boolean;
  targets: Gta6TargetView[];
  /** Conversões que ainda dá para desfazer, mais nova primeiro. */
  conversions: Gta6ConversionView[];
}

export interface Gta6Result {
  converted: string[];
  /** Victory: nome do zip gerado. VODKA: null (já está na pasta do jogo). */
  zip_name: string | null;
}

export type Gta6ExportStatus = "ready" | "older_than_ps5" | "not_on_ps5" | "damaged";

/** Um save do PC comparado com o do PS5. */
export interface Gta6ExportRow {
  slot: string;
  /** Vazio quando o save está danificado. */
  title: string;
  saved_at: string | null;
  ps5_saved_at: string | null;
  autosave: boolean;
  status: Gta6ExportStatus;
}

export interface Gta6ExportResult {
  /** Pasta criada com os zips e as instruções. */
  folder: string;
  files: string[];
}

export interface Gta6UndoPreview {
  /** Saves alterados depois da conversão (o progresso novo sai do jogo). */
  changed: string[];
  /** Saves que não existiam antes e serão retirados. */
  removed: string[];
}
