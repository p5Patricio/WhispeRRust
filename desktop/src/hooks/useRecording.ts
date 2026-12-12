import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  HotkeyErrorEventPayload,
  RecordingEventPayload,
} from "../types/engine";

function formatError(err: unknown): string {
  if (err instanceof Error) return err.message;
  if (typeof err === "string") return err;
  return "Unexpected recording error";
}

export interface UseRecordingOptions {
  engineReady: boolean;
  onRecordingStart?: () => void;
}

export interface UseRecordingResult {
  isRecording: boolean;
  recordingError: string | null;
  startRecording: () => Promise<void>;
  stopRecording: () => Promise<void>;
}

/**
 * Container hook owning push-to-talk recording state, `recording` event subscription,
 * and `recording_start` / `recording_stop` Tauri IPC calls.
 */
export function useRecording({
  engineReady,
  onRecordingStart,
}: UseRecordingOptions): UseRecordingResult {
  const [isRecording, setIsRecording] = useState<boolean>(false);
  const [recordingError, setRecordingError] = useState<string | null>(null);

  const pressActiveRef = useRef<boolean>(false);
  const isRecordingRef = useRef<boolean>(false);
  const onRecordingStartRef = useRef(onRecordingStart);
  onRecordingStartRef.current = onRecordingStart;

  useEffect(() => {
    isRecordingRef.current = isRecording;
  }, [isRecording]);

  useEffect(() => {
    if (!engineReady) {
      pressActiveRef.current = false;
      setIsRecording(false);
    }
  }, [engineReady]);

  useEffect(() => {
    let cancelled = false;
    let unlistenRecording: UnlistenFn | undefined;
    let unlistenHotkeyError: UnlistenFn | undefined;

    async function subscribe() {
      try {
        const unlisten = await listen<RecordingEventPayload>(
          "recording",
          (event) => {
            if (cancelled || !event.payload) return;
            const active = Boolean(event.payload.active);
            setIsRecording(active);
            if (active) {
              setRecordingError(null);
              onRecordingStartRef.current?.();
            } else {
              pressActiveRef.current = false;
            }
          },
        );
        if (cancelled) {
          unlisten();
        } else {
          unlistenRecording = unlisten;
        }

        const unlistenError = await listen<HotkeyErrorEventPayload>(
          "hotkey-error",
          (event) => {
            if (cancelled || !event.payload?.message) return;
            setRecordingError(event.payload.message);
          },
        );
        if (cancelled) {
          unlistenError();
        } else {
          unlistenHotkeyError = unlistenError;
        }
      } catch {
        // Ignore event registration failure outside Tauri runtime.
      }
    }

    void subscribe();

    return () => {
      cancelled = true;
      unlistenRecording?.();
      unlistenHotkeyError?.();
    };
  }, []);

  const startRecording = useCallback(async () => {
    if (!engineReady || pressActiveRef.current) return;
    pressActiveRef.current = true;
    setRecordingError(null);
    try {
      await invoke("recording_start");
    } catch (err) {
      pressActiveRef.current = false;
      setRecordingError(formatError(err));
    }
  }, [engineReady]);

  const stopRecording = useCallback(async () => {
    if (!pressActiveRef.current && !isRecordingRef.current) return;
    pressActiveRef.current = false;
    try {
      await invoke("recording_stop");
    } catch (err) {
      setRecordingError(formatError(err));
    }
  }, []);

  return {
    isRecording,
    recordingError,
    startRecording,
    stopRecording,
  };
}
