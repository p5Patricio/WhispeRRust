export type EngineState =
  | "stopped"
  | "downloading"
  | "loading"
  | "ready"
  | "error";

export interface EngineStatusPayload {
  state: EngineState;
  model?: string | null;
  gpu?: boolean | null;
  message?: string | null;
  percent?: number | null;
  recording?: boolean | null;
}

export interface ModelDownloadEventPayload {
  model: string;
  downloaded_bytes: number;
  total_bytes: number | null;
  percent: number;
}

export interface TranscriptEventPayload {
  id?: number;
  text: string;
  inference_ms?: number;
  is_final?: boolean;
}

export type RecordingMode = "ptt" | "toggle";

export interface RecordingEventPayload {
  active: boolean;
  mode?: RecordingMode | null;
  epoch?: number | null;
}

export type OverlayStateName =
  | "listening"
  | "recording"
  | "transcribing"
  | "preparing"
  | "cancelled"
  | "error"
  | "hidden";

export interface OverlayStateEventPayload {
  state: OverlayStateName;
  text: string;
  elapsed_s: number | null;
}

export interface HotkeyErrorEventPayload {
  message: string;
}

export interface TranscriptEntry {
  text: string;
  inferenceMs?: number;
  receivedAt: string;
  receivedAtMs: number;
}

export interface AudioLevelEventPayload {
  rms: number;
}

export interface GpuMemory {
  used_gb: number;
  total_gb: number;
}

export interface HistoryEntry {
  timestamp: string;
  text: string;
}

export interface HotkeysConfig {
  ptt: string;
  toggle: string | string[];
  load_model_key: string;
  cancel: string;
}

export interface WhispeRRustConfig {
  app: {
    first_run: boolean;
    load_on_start: boolean;
  };
  model: {
    name: string;
    device: string;
  };
  audio: {
    device: string;
    sample_rate: number;
    channels: number;
    dtype: string;
    queue_maxsize: number;
    notification_sounds: boolean;
  };
  hotkeys: HotkeysConfig;
  overlay: {
    enabled: boolean;
    position: string;
    opacity: number;
    font_size: number;
  };
  transcription: {
    language: string;
    prompt: string;
    min_duration: number;
    max_duration: number;
    threads: number;
    beam_size: number;
    suppress_non_speech: boolean;
    vad: boolean;
  };
}

export interface ModelOptionInfo {
  name: string;
  downloaded: boolean;
}

export interface ModelsOverview {
  auto_resolved_model: string;
  models: ModelOptionInfo[];
}

export interface AudioDeviceOption {
  value: string;
  label: string;
}

export interface SaveConfigOutcome {
  restart_required: string[];
  next_load_changes: string[];
}

export interface HotkeyFieldErrors {
  ptt: string | null;
  toggle: string | null;
  cancel: string | null;
  load_model_key: string | null;
}

export interface SystemInfo {
  version: string;
  config_path: string;
}
