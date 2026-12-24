import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  EngineState,
  EngineStatusPayload,
  ModelDownloadEventPayload,
  TranscriptEntry,
  TranscriptEventPayload,
} from "../types/engine";

const VALID_ENGINE_STATES: ReadonlySet<EngineState> = new Set([
  "stopped",
  "downloading",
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
  downloadProgress: ModelDownloadEventPayload | null;
  gameMode: boolean;
  lastTranscript: TranscriptEntry | null;
  finalTranscriptCount: number;
  lastFinalHadText: boolean;
  hasResolvedStatus: boolean;
  isPending: boolean;
  loadEngine: () => Promise<void>;
  toggleGameMode: (nextEnabled: boolean) => Promise<void>;
  beginNewUtterance: () => void;
}

/**
 * Container hook managing engine lifecycle, Game Mode toggles,
 * and Tauri event subscriptions (`engine-status`, `model-download`, `transcript`).
 */
export function useEngine(): UseEngineResult {
  const [status, setStatus] = useState<EngineState>("stopped");
  const [model, setModel] = useState<string | null>(null);
  const [gpu, setGpu] = useState<boolean | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [downloadProgress, setDownloadProgress] =
    useState<ModelDownloadEventPayload | null>(null);
  const [gameMode, setGameMode] = useState<boolean>(false);
  const [lastTranscript, setLastTranscript] = useState<TranscriptEntry | null>(null);
  const [lastFinal, setLastFinal] = useState<{ count: number; hasText: boolean }>({
    count: 0,
    hasText: false,
  });
  const [hasResolvedStatus, setHasResolvedStatus] = useState<boolean>(false);
  const [isPending, setIsPending] = useState<boolean>(false);
  const utteranceCompleteRef = useRef<boolean>(true);
  const utteranceHasTextRef = useRef<boolean>(false);

  const beginNewUtterance = useCallback(() => {
    utteranceCompleteRef.current = true;
    utteranceHasTextRef.current = false;
  }, []);

  const applyStatusPayload = useCallback((payload: EngineStatusPayload | null | undefined) => {
    if (!payload) return;
    if (isEngineState(payload.state)) {
      setStatus(payload.state);
      setHasResolvedStatus(true);
      if (payload.state === "downloading") {
        const nextModel = payload.model ?? "model";
        const nextPercent = Math.max(0, Math.min(100, payload.percent ?? 0));
        setDownloadProgress((prev) =>
          prev && prev.model === nextModel
            ? { ...prev, percent: nextPercent }
            : {
                model: nextModel,
                downloaded_bytes: 0,
                total_bytes: null,
                percent: nextPercent,
              },
        );
      } else {
        setDownloadProgress(null);
      }
      if (
        payload.state === "loading" ||
        payload.state === "downloading" ||
        payload.state === "ready"
      ) {
        setGameMode(false);
      }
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
    let unlistenDownload: UnlistenFn | undefined;
    let unlistenTranscript: UnlistenFn | undefined;

    async function init() {
      try {
        const initial = await invoke<EngineStatusPayload>("engine_status");
        if (!cancelled) {
          applyStatusPayload(initial);
        }
      } catch {
        // Ignore when running outside Tauri runtime (e.g., standalone Vite preview).
      } finally {
        if (!cancelled) {
          setHasResolvedStatus(true);
        }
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

        const unlistenB = await listen<ModelDownloadEventPayload>("model-download", (event) => {
          if (!cancelled && event.payload) {
            setDownloadProgress(event.payload);
          }
        });
        if (cancelled) {
          unlistenB();
        } else {
          unlistenDownload = unlistenB;
        }

        const unlistenC = await listen<TranscriptEventPayload>("transcript", (event) => {
          if (cancelled || !event.payload) return;
          const chunkText = event.payload.text?.trim();
          const isFinal = Boolean(event.payload.is_final);
          const shouldStartNew = utteranceCompleteRef.current;

          if (shouldStartNew) {
            utteranceHasTextRef.current = false;
          }

          if (!chunkText) {
            if (isFinal) {
              const hadText = utteranceHasTextRef.current;
              utteranceCompleteRef.current = true;
              utteranceHasTextRef.current = false;
              setLastFinal((prev) => ({ count: prev.count + 1, hasText: hadText }));
            }
            return;
          }

          utteranceHasTextRef.current = true;
          const now = new Date();
          setLastTranscript((prev) => ({
            text:
              shouldStartNew || !prev?.text
                ? chunkText
                : `${prev.text} ${chunkText}`,
            inferenceMs: event.payload.inference_ms,
            receivedAt: formatTimestamp(now),
            receivedAtMs: now.getTime(),
          }));
          utteranceCompleteRef.current = isFinal;
          if (isFinal) {
            utteranceHasTextRef.current = false;
            setLastFinal((prev) => ({ count: prev.count + 1, hasText: true }));
          }
        });
        if (cancelled) {
          unlistenC();
        } else {
          unlistenTranscript = unlistenC;
        }
      } catch {
        // Ignore event registration failure outside Tauri runtime.
      }
    }

    void init();

    return () => {
      cancelled = true;
      unlistenStatus?.();
      unlistenDownload?.();
      unlistenTranscript?.();
    };
  }, [applyStatusPayload]);

  const loadEngine = useCallback(async () => {
    setIsPending(true);
    setError(null);
    setGameMode(false);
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
    downloadProgress,
    gameMode,
    lastTranscript,
    finalTranscriptCount: lastFinal.count,
    lastFinalHadText: lastFinal.hasText,
    hasResolvedStatus,
    isPending,
    loadEngine,
    toggleGameMode,
    beginNewUtterance,
  };
}
