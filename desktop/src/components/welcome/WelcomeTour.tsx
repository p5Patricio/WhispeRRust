import { useEffect, useRef } from "react";
import { usePrefersReducedMotion } from "../../hooks/usePrefersReducedMotion";
import type {
  EngineState,
  HotkeysConfig,
  ModelDownloadEventPayload,
  RecordingMode,
} from "../../types/engine";
import { ReadyStep } from "./ReadyStep";
import { TryItStep } from "./TryItStep";
import { useWelcome } from "./useWelcome";
import { WelcomeStep } from "./WelcomeStep";

export interface WelcomeTourProps {
  isFirstRun: boolean;
  engineStatus: EngineState;
  hasResolvedEngineStatus: boolean;
  engineModel: string | null;
  configuredModel: string;
  gpu: boolean | null;
  engineError: string | null;
  downloadProgress: ModelDownloadEventPayload | null;
  engineIsPending: boolean;
  loadEngine: () => Promise<void>;
  isRecording: boolean;
  isTranscribing: boolean;
  recordingMode: RecordingMode;
  wasCancelled: boolean;
  recordingError: string | null;
  finalTranscriptCount: number;
  lastFinalHadText: boolean;
  clearRecordingError: () => void;
  hotkeys: HotkeysConfig;
  configuredAudioDevice: string;
  onExit: (reason: "complete" | "skip") => void;
}

export function WelcomeTour({
  isFirstRun,
  engineStatus,
  hasResolvedEngineStatus,
  engineModel,
  configuredModel,
  gpu,
  engineError,
  downloadProgress,
  engineIsPending,
  loadEngine,
  isRecording,
  isTranscribing,
  recordingMode,
  wasCancelled,
  recordingError,
  finalTranscriptCount,
  lastFinalHadText,
  clearRecordingError,
  hotkeys,
  configuredAudioDevice,
  onExit,
}: WelcomeTourProps) {
  const reducedMotion = usePrefersReducedMotion();
  const welcomeHeadingRef = useRef<HTMLHeadingElement | null>(null);
  const readyHeadingRef = useRef<HTMLHeadingElement | null>(null);

  const {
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
  } = useWelcome({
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
  });

  useEffect(() => {
    if (step === 1) {
      welcomeHeadingRef.current?.focus();
    } else if (step === 3) {
      readyHeadingRef.current?.focus();
    }
  }, [step]);

  return (
    <div className="flex h-screen w-screen flex-col overflow-hidden bg-night text-ink select-none">
      <div className="mx-auto flex h-full min-h-0 w-full max-w-[920px] flex-col px-8 py-6">
        <header className="flex shrink-0 items-center justify-between gap-4">
          <span className="text-[13px] text-mist tabular-nums">
            Step {step} of 3
          </span>
          <button
            type="button"
            disabled={isCompleting}
            onClick={() => void finishTour("skip")}
            className="cursor-pointer rounded-md px-2 py-1 text-[13px] font-medium text-mist transition-colors hover:text-ink disabled:cursor-not-allowed disabled:opacity-50"
          >
            Skip tour
          </button>
        </header>

        <main
          key={step}
          className={`flex min-h-0 flex-1 items-center py-4 ${
            reducedMotion ? "" : "wk-step-fade"
          }`}
        >
          {step === 1 ? (
            <WelcomeStep
              status={engineStatus}
              model={engineModel}
              configuredModel={configuredModel}
              gpu={gpu}
              error={engineError}
              downloadProgress={downloadProgress}
              isPending={engineIsPending}
              hasResolvedStatus={hasResolvedEngineStatus}
              onRetryLoad={() => void loadEngine()}
              headingRef={welcomeHeadingRef}
            />
          ) : step === 2 ? (
            <TryItStep
              engineStatus={engineStatus}
              downloadProgress={downloadProgress}
              engineError={engineError}
              engineIsPending={engineIsPending}
              onRetryLoad={() => void loadEngine()}
              hotkeys={hotkeys}
              isRecording={isRecording}
              isTranscribing={isTranscribing}
              recordingMode={recordingMode}
              wasCancelled={wasCancelled}
              recordingError={recordingError}
              tryOutcome={tryOutcome}
              audioDevices={audioDevices}
              selectedDevice={selectedDevice}
              deviceError={deviceError}
              micSettingsError={micSettingsError}
              onSelectAudioDevice={(device) => void selectAudioDevice(device)}
              onOpenMicrophoneSettings={() => void openMicrophoneSettings()}
              reducedMotion={reducedMotion}
            />
          ) : (
            <ReadyStep
              hotkeys={hotkeys}
              gpu={gpu}
              autostart={autostart}
              autostartError={autostartError}
              onToggleAutostart={(next) => void toggleAutostart(next)}
              headingRef={readyHeadingRef}
            />
          )}
        </main>

        <footer className="flex shrink-0 items-center justify-between gap-4 border-t border-rim pt-4">
          <button
            type="button"
            disabled={step === 1 || isCompleting}
            onClick={goBack}
            className="wk-btn-ghost"
          >
            Back
          </button>

          {step < 3 ? (
            <button type="button" onClick={goNext} className="wk-btn-primary">
              Next
            </button>
          ) : (
            <button
              type="button"
              disabled={isCompleting}
              onClick={() => void finishTour("complete")}
              className="wk-btn-primary"
            >
              Start dictating
            </button>
          )}
        </footer>
      </div>
    </div>
  );
}
