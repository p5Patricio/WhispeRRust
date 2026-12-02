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
}

export interface TranscriptEntry {
  text: string;
  inferenceMs?: number;
  receivedAt: string;
}
