// Espelho dos tipos enviados pelos comandos Tauri (src-tauri/src/views.rs e commands.rs).

export type Store = "steam" | "epic" | "gog" | "xbox" | "emulador" | "sem_loja";
export type Source = "manifesto" | "emulador" | "heuristica" | "manual";
export type Priority = "alta" | "media" | "baixa";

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
  grande: boolean;
  confirmado: boolean;
  cover_url: string | null;
  last_played?: string | null;
}

export type DestinationKind =
  | { tipo: "pasta_sincronizada"; provedor: "one_drive" | "google_drive" | "dropbox" }
  | { tipo: "disco_removivel" }
  | { tipo: "pasta_local" }
  | { tipo: "nuvem"; provedor: "gdrive" };

export interface Destination {
  id: string;
  label: string;
  kind: DestinationKind;
  root: string;
  available: boolean;
  free_bytes: number | null;
  has_backup: boolean;
  cliente_ativo?: boolean | null;
}

export interface BackupResultView {
  game_id: string;
  destination_id: string;
  status: "criado" | "sem_mudanca" | "erro";
  message: string | null;
}

export interface SnapshotView {
  stem: string;
  created: string;
  pinned: boolean;
  total_bytes: number;
  seguranca: boolean;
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
  portatil?: boolean;
}

export interface AutoStatusView {
  paused: boolean;
  running: string[];
  waiting: number;
  pending: number;
  last_backup: string | null;
  at_risk: number;
  copying: boolean;
  last_error: string | null;
  nuvem?: StatusNuvem[];
}

export interface StatusNuvem {
  destination_id: string;
  pendentes: number;
  enviando: boolean;
  erro: string | null;
  precisa_entrar: boolean;
}

export type LoteResultado =
  | { tipo: "restaurado"; arquivos: number; seguranca: string | null }
  | { tipo: "precisa_de_pasta"; faltando: number }
  | { tipo: "erro"; mensagem: string };

export interface LoteItemView {
  game_id: string;
  game_name: string;
  resultado: LoteResultado;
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
