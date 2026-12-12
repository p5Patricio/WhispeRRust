export type EngineState = "stopped" | "loading" | "ready" | "error";

export interface EngineStatusPayload {
  state: EngineState;
  model?: string | null;
  gpu?: boolean | null;
  message?: string | null;
  recording?: boolean | null;
}

export interface TranscriptEventPayload {
  id?: number;
  text: string;
  inference_ms?: number;
  is_final?: boolean;
}

export interface RecordingEventPayload {
  active: boolean;
}

export interface HotkeyErrorEventPayload {
  message: string;
}

export interface TranscriptEntry {
  text: string;
  inferenceMs?: number;
  receivedAt: string;
}
