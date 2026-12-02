import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  EngineState,
  EngineStatusPayload,
  TranscriptEntry,
  TranscriptEventPayload,
} from "../types/engine";

const VALID_ENGINE_STATES: ReadonlySet<EngineState> = new Set([
  "stopped",
  "loading",
  "ready",
  "error",
]);

function isEngineState(value: unknown): value is EngineState {
  return typeof value === "string" && VALID_ENGINE_STATES.has(value as EngineState);
}

function formatError(err: unknown): string {
  if (err instanceof Error) return err.message;
  if (typeof err === "string") return err;
  return "Unexpected engine error";
}

function formatTimestamp(date: Date): string {
  return date.toLocaleTimeString([], {
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
  });
}

export interface UseEngineResult {
  status: EngineState;
  model: string | null;
  gpu: boolean | null;
  error: string | null;
  gameMode: boolean;
  lastTranscript: TranscriptEntry | null;
  isPending: boolean;
  loadEngine: () => Promise<void>;
  toggleGameMode: (nextEnabled: boolean) => Promise<void>;
  beginNewUtterance: () => void;
}

/**
 * Container hook managing engine lifecycle, Game Mode toggles,
 * and Tauri event subscriptions (`engine-status`, `transcript`).
 */
export function useEngine(): UseEngineResult {
  const [status, setStatus] = useState<EngineState>("stopped");
  const [model, setModel] = useState<string | null>(null);
  const [gpu, setGpu] = useState<boolean | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [gameMode, setGameMode] = useState<boolean>(false);
  const [lastTranscript, setLastTranscript] = useState<TranscriptEntry | null>(null);
  const [isPending, setIsPending] = useState<boolean>(false);
  const utteranceCompleteRef = useRef<boolean>(true);

  const beginNewUtterance = useCallback(() => {
    utteranceCompleteRef.current = true;
  }, []);

  const applyStatusPayload = useCallback((payload: EngineStatusPayload | null | undefined) => {
    if (!payload) return;
    if (isEngineState(payload.state)) {
      setStatus(payload.state);
    }
    if (payload.model !== undefined) {
      setModel(payload.model ?? null);
    }
    if (payload.gpu !== undefined) {
      setGpu(payload.gpu ?? null);
    }
    if (payload.state === "error") {
      setError(payload.message ?? "Engine reported an error");
    } else if (payload.message === null) {
      setError(null);
    }
  }, []);

  useEffect(() => {
    let cancelled = false;
    let unlistenStatus: UnlistenFn | undefined;
    let unlistenTranscript: UnlistenFn | undefined;

    async function init() {
      try {
        const initial = await invoke<EngineStatusPayload>("engine_status");
        if (!cancelled) {
          applyStatusPayload(initial);
        }
      } catch {
        // Ignore when running outside Tauri runtime (e.g., standalone Vite preview).
      }

      try {
        const unlistenA = await listen<EngineStatusPayload>("engine-status", (event) => {
          if (!cancelled) {
            applyStatusPayload(event.payload);
          }
        });
        if (cancelled) {
          unlistenA();
        } else {
          unlistenStatus = unlistenA;
        }

        const unlistenB = await listen<TranscriptEventPayload>("transcript", (event) => {
          if (cancelled || !event.payload) return;
          const chunkText = event.payload.text?.trim();
          const isFinal = Boolean(event.payload.is_final);
          const shouldStartNew = utteranceCompleteRef.current;

          if (!chunkText) {
            if (isFinal) {
              utteranceCompleteRef.current = true;
            }
            return;
          }

          setLastTranscript((prev) => ({
            text:
              shouldStartNew || !prev?.text
                ? chunkText
                : `${prev.text} ${chunkText}`,
            inferenceMs: event.payload.inference_ms,
            receivedAt: formatTimestamp(new Date()),
          }));
          utteranceCompleteRef.current = isFinal;
        });
        if (cancelled) {
          unlistenB();
        } else {
          unlistenTranscript = unlistenB;
        }
      } catch {
        // Ignore event registration failure outside Tauri runtime.
      }
    }

    void init();

    return () => {
      cancelled = true;
      unlistenStatus?.();
      unlistenTranscript?.();
    };
  }, [applyStatusPayload]);

  const loadEngine = useCallback(async () => {
    setIsPending(true);
    setError(null);
    try {
      await invoke("engine_load");
    } catch (err) {
      setError(formatError(err));
    } finally {
      setIsPending(false);
    }
  }, []);

  const toggleGameMode = useCallback(async (nextEnabled: boolean) => {
    setIsPending(true);
    setError(null);
    try {
      await invoke(nextEnabled ? "game_mode_on" : "game_mode_off");
      setGameMode(nextEnabled);
    } catch (err) {
      setError(formatError(err));
    } finally {
      setIsPending(false);
    }
  }, []);

  return {
    status,
    model,
    gpu,
    error,
    gameMode,
    lastTranscript,
    isPending,
    loadEngine,
    toggleGameMode,
    beginNewUtterance,
  };
}
