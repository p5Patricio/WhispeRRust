import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  HotkeyErrorEventPayload,
  RecordingEventPayload,
  RecordingMode,
  TranscriptEventPayload,
} from "../types/engine";

const TRANSCRIBING_SAFETY_TIMEOUT_MS = 30_000;

function extractEpoch(chunkId: number | undefined): number | null {
  if (typeof chunkId !== "number" || !Number.isFinite(chunkId)) {
    return null;
  }
  return Math.floor(chunkId / 4294967296);
}

function formatError(err: unknown): string {
  if (err instanceof Error) return err.message;
  if (typeof err === "string") return err;
  return "Unexpected recording error";
}

export interface UseRecordingOptions {
  engineReady: boolean;
  finalTranscriptCount?: number;
  onRecordingStart?: () => void;
}

export interface UseRecordingResult {
  isRecording: boolean;
  isTranscribing: boolean;
  recordingMode: RecordingMode;
  elapsedSeconds: number;
  wasCancelled: boolean;
  recordingError: string | null;
  startRecording: () => Promise<void>;
  stopRecording: () => Promise<void>;
  clearRecordingError: () => void;
}

/**
 * Container hook owning push-to-talk recording state, `recording` / `recording-cancelled`
 * event subscriptions, and `recording_start` / `recording_stop` Tauri IPC calls.
 */
export function useRecording({
  engineReady,
  finalTranscriptCount = 0,
  onRecordingStart,
}: UseRecordingOptions): UseRecordingResult {
  const [isRecording, setIsRecording] = useState<boolean>(false);
  const [isTranscribing, setIsTranscribing] = useState<boolean>(false);
  const [recordingMode, setRecordingMode] = useState<RecordingMode>("ptt");
  const [elapsedSeconds, setElapsedSeconds] = useState<number>(0);
  const [wasCancelled, setWasCancelled] = useState<boolean>(false);
  const [recordingError, setRecordingError] = useState<string | null>(null);

  const pressActiveRef = useRef<boolean>(false);
  const isRecordingRef = useRef<boolean>(false);
  const wasCancelledRef = useRef<boolean>(false);
  const activeEpochRef = useRef<number | null>(null);
  const transcribingEpochRef = useRef<number | null>(null);
  const completedEpochRef = useRef<number | null>(null);
  const cancelTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const transcribingTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const onRecordingStartRef = useRef(onRecordingStart);
  onRecordingStartRef.current = onRecordingStart;

  const clearCancelBadge = useCallback(() => {
    if (cancelTimerRef.current !== null) {
      clearTimeout(cancelTimerRef.current);
      cancelTimerRef.current = null;
    }
    wasCancelledRef.current = false;
    setWasCancelled(false);
  }, []);

  const clearTranscribing = useCallback(() => {
    if (transcribingTimerRef.current !== null) {
      clearTimeout(transcribingTimerRef.current);
      transcribingTimerRef.current = null;
    }
    setIsTranscribing(false);
  }, []);

  useEffect(() => {
    isRecordingRef.current = isRecording;
  }, [isRecording]);

  useEffect(() => {
    if (!isRecording) {
      setElapsedSeconds(0);
      return;
    }
    const startedAt = Date.now();
    setElapsedSeconds(0);
    const id = setInterval(() => {
      setElapsedSeconds(Math.floor((Date.now() - startedAt) / 1000));
    }, 250);
    return () => clearInterval(id);
  }, [isRecording]);

  useEffect(() => {
    if (finalTranscriptCount > 0) {
      clearTranscribing();
    }
  }, [finalTranscriptCount, clearTranscribing]);

  useEffect(() => {
    if (!engineReady) {
      pressActiveRef.current = false;
      activeEpochRef.current = null;
      transcribingEpochRef.current = null;
      completedEpochRef.current = null;
      setIsRecording(false);
      clearTranscribing();
      clearCancelBadge();
    }
  }, [engineReady, clearCancelBadge, clearTranscribing]);

  useEffect(() => {
    let cancelled = false;
    let unlistenRecording: UnlistenFn | undefined;
    let unlistenCancelled: UnlistenFn | undefined;
    let unlistenTranscript: UnlistenFn | undefined;
    let unlistenHotkeyError: UnlistenFn | undefined;

    async function subscribe() {
      try {
        const unlisten = await listen<RecordingEventPayload>(
          "recording",
          (event) => {
            if (cancelled || !event.payload) return;
            const active = Boolean(event.payload.active);
            const wasActive = isRecordingRef.current;
            isRecordingRef.current = active;
            setIsRecording(active);
            if (active) {
              activeEpochRef.current = event.payload.epoch ?? null;
              transcribingEpochRef.current = null;
              completedEpochRef.current = null;
              setRecordingMode(event.payload.mode ?? "ptt");
              clearCancelBadge();
              clearTranscribing();
              setRecordingError(null);
              onRecordingStartRef.current?.();
            } else {
              const stoppedEpoch = activeEpochRef.current;
              activeEpochRef.current = null;
              pressActiveRef.current = false;
              const alreadyCompleted =
                stoppedEpoch !== null && completedEpochRef.current === stoppedEpoch;
              completedEpochRef.current = null;
              if (wasActive && !wasCancelledRef.current && !alreadyCompleted) {
                transcribingEpochRef.current = stoppedEpoch;
                setIsTranscribing(true);
                if (transcribingTimerRef.current !== null) {
                  clearTimeout(transcribingTimerRef.current);
                }
                transcribingTimerRef.current = setTimeout(() => {
                  transcribingTimerRef.current = null;
                  transcribingEpochRef.current = null;
                  setIsTranscribing(false);
                }, TRANSCRIBING_SAFETY_TIMEOUT_MS);
              }
            }
          },
        );
        if (cancelled) {
          unlisten();
        } else {
          unlistenRecording = unlisten;
        }

        const unlistenCancelEvent = await listen("recording-cancelled", () => {
          if (cancelled) return;
          pressActiveRef.current = false;
          isRecordingRef.current = false;
          activeEpochRef.current = null;
          transcribingEpochRef.current = null;
          completedEpochRef.current = null;
          setIsRecording(false);
          clearTranscribing();
          if (cancelTimerRef.current !== null) {
            clearTimeout(cancelTimerRef.current);
          }
          wasCancelledRef.current = true;
          setWasCancelled(true);
          cancelTimerRef.current = setTimeout(() => {
            cancelTimerRef.current = null;
            wasCancelledRef.current = false;
            setWasCancelled(false);
          }, 1500);
        });
        if (cancelled) {
          unlistenCancelEvent();
        } else {
          unlistenCancelled = unlistenCancelEvent;
        }

        const unlistenTx = await listen<TranscriptEventPayload>(
          "transcript",
          (event) => {
            if (cancelled || !event.payload?.is_final) return;
            const epoch = extractEpoch(event.payload.id);
            if (isRecordingRef.current) {
              if (epoch === null || epoch === activeEpochRef.current) {
                completedEpochRef.current = activeEpochRef.current;
              }
              return;
            }
            if (
              transcribingEpochRef.current === null ||
              epoch === null ||
              epoch === transcribingEpochRef.current
            ) {
              transcribingEpochRef.current = null;
              clearTranscribing();
            }
          },
        );
        if (cancelled) {
          unlistenTx();
        } else {
          unlistenTranscript = unlistenTx;
        }

        const unlistenError = await listen<HotkeyErrorEventPayload>(
          "hotkey-error",
          (event) => {
            if (cancelled || !event.payload?.message) return;
            transcribingEpochRef.current = null;
            clearTranscribing();
            setRecordingError(event.payload.message);
          },
        );
        if (cancelled) {
          unlistenError();
        } else {
          unlistenHotkeyError = unlistenError;
        }

        const startupErrors = await invoke<string[]>("get_startup_errors");
        if (!cancelled && Array.isArray(startupErrors) && startupErrors.length > 0) {
          setRecordingError((prev) => prev ?? startupErrors.join("\n"));
        }
      } catch {
        // Ignore event registration failure outside Tauri runtime.
      }
    }

    void subscribe();

    return () => {
      cancelled = true;
      unlistenRecording?.();
      unlistenCancelled?.();
      unlistenTranscript?.();
      unlistenHotkeyError?.();
      if (cancelTimerRef.current !== null) {
        clearTimeout(cancelTimerRef.current);
        cancelTimerRef.current = null;
      }
      if (transcribingTimerRef.current !== null) {
        clearTimeout(transcribingTimerRef.current);
        transcribingTimerRef.current = null;
      }
    };
  }, [clearCancelBadge, clearTranscribing]);

  const startRecording = useCallback(async () => {
    if (!engineReady || pressActiveRef.current) return;
    pressActiveRef.current = true;
    clearCancelBadge();
    clearTranscribing();
    setRecordingError(null);
    try {
      await invoke("recording_start");
    } catch (err) {
      pressActiveRef.current = false;
      setRecordingError(formatError(err));
    }
  }, [engineReady, clearCancelBadge, clearTranscribing]);

  const stopRecording = useCallback(async () => {
    if (!pressActiveRef.current && !isRecordingRef.current) return;
    pressActiveRef.current = false;
    try {
      await invoke("recording_stop");
    } catch (err) {
      clearTranscribing();
      setRecordingError(formatError(err));
    }
  }, [clearTranscribing]);

  const clearRecordingError = useCallback(() => {
    setRecordingError(null);
  }, []);

  return {
    isRecording,
    isTranscribing,
    recordingMode,
    elapsedSeconds,
    wasCancelled,
    recordingError,
    startRecording,
    stopRecording,
    clearRecordingError,
  };
}
