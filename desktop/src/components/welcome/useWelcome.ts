import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { AudioDeviceOption, EngineState } from "../../types/engine";

export type WelcomeStepNumber = 1 | 2 | 3;
export type TryDictationOutcome = "idle" | "success" | "empty";

const DEFAULT_AUDIO_DEVICES: AudioDeviceOption[] = [
  { value: "", label: "System default" },
];

function formatError(err: unknown): string {
  if (err instanceof Error) return err.message;
  if (typeof err === "string") return err;
  return "Unexpected error";
}

export interface UseWelcomeOptions {
  isFirstRun: boolean;
  engineStatus: EngineState;
  hasResolvedEngineStatus: boolean;
  engineIsPending: boolean;
  loadEngine: () => Promise<void>;
  isRecording: boolean;
  wasCancelled: boolean;
  finalTranscriptCount: number;
  lastFinalHadText: boolean;
  clearRecordingError: () => void;
  configuredAudioDevice: string;
  onExit: (reason: "complete" | "skip") => void;
}

export interface UseWelcomeResult {
  step: WelcomeStepNumber;
  goNext: () => void;
  goBack: () => void;
  audioDevices: AudioDeviceOption[];
  selectedDevice: string;
  deviceError: string | null;
  micSettingsError: string | null;
  tryOutcome: TryDictationOutcome;
  autostart: boolean;
  autostartError: string | null;
  isCompleting: boolean;
  selectAudioDevice: (nextDevice: string) => Promise<void>;
  openMicrophoneSettings: () => Promise<void>;
  toggleAutostart: (next: boolean) => Promise<void>;
  finishTour: (reason: "complete" | "skip") => Promise<void>;
}

/**
 * Coordinates the three-step welcome tour without duplicating engine,
 * recording, or config event subscriptions owned by `App`.
 */
export function useWelcome({
  isFirstRun,
  engineStatus,
  hasResolvedEngineStatus,
  engineIsPending,
  loadEngine,
  isRecording,
  wasCancelled,
  finalTranscriptCount,
  lastFinalHadText,
  clearRecordingError,
  configuredAudioDevice,
  onExit,
}: UseWelcomeOptions): UseWelcomeResult {
  const [step, setStep] = useState<WelcomeStepNumber>(1);
  const [audioDevices, setAudioDevices] =
    useState<AudioDeviceOption[]>(DEFAULT_AUDIO_DEVICES);
  const [selectedDevice, setSelectedDevice] = useState<string>(
    configuredAudioDevice,
  );
  const [deviceError, setDeviceError] = useState<string | null>(null);
  const [micSettingsError, setMicSettingsError] = useState<string | null>(null);
  const [tryOutcome, setTryOutcome] = useState<TryDictationOutcome>("idle");
  const [autostart, setAutostart] = useState<boolean>(false);
  const [autostartError, setAutostartError] = useState<string | null>(null);
  const [isCompleting, setIsCompleting] = useState<boolean>(false);

  const didAutoLoadRef = useRef<boolean>(false);
  const completingRef = useRef<boolean>(false);
  const lastProcessedFinalRef = useRef<number>(finalTranscriptCount);

  useEffect(() => {
    setSelectedDevice(configuredAudioDevice);
  }, [configuredAudioDevice]);

  useEffect(() => {
    if (
      isFirstRun &&
      hasResolvedEngineStatus &&
      engineStatus === "stopped" &&
      !didAutoLoadRef.current &&
      !engineIsPending
    ) {
      didAutoLoadRef.current = true;
      void loadEngine();
    }
  }, [engineIsPending, engineStatus, hasResolvedEngineStatus, isFirstRun, loadEngine]);

  useEffect(() => {
    let cancelled = false;

    async function loadInitialMetadata() {
      try {
        const devices = await invoke<AudioDeviceOption[]>(
          "list_audio_input_devices",
        );
        if (!cancelled && Array.isArray(devices) && devices.length > 0) {
          setAudioDevices(devices);
        }
      } catch {
        // Ignore outside Tauri runtime and keep default list.
      }

      try {
        const enabled = await invoke<boolean>("get_autostart");
        if (!cancelled) {
          setAutostart(Boolean(enabled));
        }
      } catch {
        // Ignore outside Tauri runtime and keep false.
      }
    }

    void loadInitialMetadata();

    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    if (step !== 2) {
      lastProcessedFinalRef.current = finalTranscriptCount;
      return;
    }

    if (isRecording) {
      setTryOutcome((prev) => (prev === "empty" ? "idle" : prev));
    }

    if (finalTranscriptCount > lastProcessedFinalRef.current) {
      lastProcessedFinalRef.current = finalTranscriptCount;
      if (lastFinalHadText) {
        setTryOutcome("success");
      } else if (!wasCancelled) {
        setTryOutcome("empty");
      }
    }
  }, [finalTranscriptCount, isRecording, lastFinalHadText, step, wasCancelled]);

  const goNext = useCallback(() => {
    setStep((prev) => (prev < 3 ? ((prev + 1) as WelcomeStepNumber) : 3));
  }, []);

  const goBack = useCallback(() => {
    setStep((prev) => (prev > 1 ? ((prev - 1) as WelcomeStepNumber) : 1));
  }, []);

  const selectAudioDevice = useCallback(
    async (nextDevice: string) => {
      const prevDevice = selectedDevice;
      setSelectedDevice(nextDevice);
      setDeviceError(null);
      setMicSettingsError(null);
      clearRecordingError();
      try {
        await invoke("set_audio_device", { device: nextDevice });
      } catch (err) {
        setSelectedDevice(prevDevice);
        setDeviceError(formatError(err));
      }
    },
    [clearRecordingError, selectedDevice],
  );

  const openMicrophoneSettings = useCallback(async () => {
    setMicSettingsError(null);
    try {
      await invoke("open_microphone_settings");
    } catch (err) {
      setMicSettingsError(formatError(err));
    }
  }, []);

  const toggleAutostart = useCallback(
    async (next: boolean) => {
      const prev = autostart;
      setAutostart(next);
      setAutostartError(null);
      try {
        await invoke("set_autostart", { enabled: next });
      } catch (err) {
        setAutostart(prev);
        setAutostartError(formatError(err));
      }
    },
    [autostart],
  );

  const finishTour = useCallback(
    async (reason: "complete" | "skip") => {
      if (completingRef.current) {
        return;
      }
      completingRef.current = true;
      setIsCompleting(true);
      try {
        if (isFirstRun) {
          await invoke("complete_welcome");
        }
      } catch {
        // Still enter the app if persisting first_run fails.
      } finally {
        completingRef.current = false;
        setIsCompleting(false);
        onExit(reason);
      }
    },
    [isFirstRun, onExit],
  );

  return {
    step,
    goNext,
    goBack,
    audioDevices,
    selectedDevice,
    deviceError,
    micSettingsError,
    tryOutcome,
    autostart,
    autostartError,
    isCompleting,
    selectAudioDevice,
    openMicrophoneSettings,
    toggleAutostart,
    finishTour,
  };
}
