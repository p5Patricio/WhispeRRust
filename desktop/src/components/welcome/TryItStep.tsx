import { useEffect, useRef } from "react";
import { useAudioSignal, WAVEFORM_BAR_BASE } from "../../hooks/useAudioLevel";
import type {
  AudioDeviceOption,
  EngineState,
  HotkeysConfig,
  ModelDownloadEventPayload,
  RecordingMode,
} from "../../types/engine";
import { friendlyErrorMessage } from "../../utils/formatters";
import { formatHotkey } from "../HotkeyHint";
import type { TryDictationOutcome } from "./useWelcome";

function keycapFontClass(label: string): string {
  const len = label.length;
  if (len <= 3) return "text-[54px]";
  if (len <= 6) return "text-[36px]";
  return "text-[22px]";
}

export interface TryItStepProps {
  engineStatus: EngineState;
  downloadProgress: ModelDownloadEventPayload | null;
  engineError: string | null;
  engineIsPending: boolean;
  onRetryLoad: () => void;
  hotkeys: HotkeysConfig;
  isRecording: boolean;
  isTranscribing: boolean;
  recordingMode: RecordingMode;
  wasCancelled: boolean;
  recordingError: string | null;
  tryOutcome: TryDictationOutcome;
  audioDevices: AudioDeviceOption[];
  selectedDevice: string;
  deviceError: string | null;
  micSettingsError: string | null;
  onSelectAudioDevice: (device: string) => void;
  onOpenMicrophoneSettings: () => void;
  reducedMotion: boolean;
}

export function TryItStep({
  engineStatus,
  downloadProgress,
  engineError,
  engineIsPending,
  onRetryLoad,
  hotkeys,
  isRecording,
  isTranscribing,
  recordingMode,
  wasCancelled,
  recordingError,
  tryOutcome,
  audioDevices,
  selectedDevice,
  deviceError,
  micSettingsError,
  onSelectAudioDevice,
  onOpenMicrophoneSettings,
  reducedMotion,
}: TryItStepProps) {
  const headingRef = useRef<HTMLHeadingElement | null>(null);
  const textareaRef = useRef<HTMLTextAreaElement | null>(null);
  const prevEngineReadyRef = useRef<boolean>(false);

  const engineReady = engineStatus === "ready";
  const pttLabel = formatHotkey(hotkeys.ptt) || "F9";
  const toggleLabel = formatHotkey(hotkeys.toggle) || "F10";
  const downloadPercent = Math.max(
    0,
    Math.min(100, Math.round(downloadProgress?.percent ?? 0)),
  );

  const { levels, level } = useAudioSignal(isRecording, reducedMotion);

  const hasSavedAudioDevice =
    selectedDevice.trim() !== "" &&
    !audioDevices.some((dev) => dev.value === selectedDevice);

  useEffect(() => {
    if (engineReady) {
      textareaRef.current?.focus();
    } else {
      headingRef.current?.focus();
    }
    prevEngineReadyRef.current = engineReady;
    // Focus management on step mount intentionally runs once.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    if (engineReady && !prevEngineReadyRef.current) {
      textareaRef.current?.focus();
    }
    prevEngineReadyRef.current = engineReady;
  }, [engineReady]);

  const refocusTextarea = () => {
    if (!engineReady) return;
    requestAnimationFrame(() => {
      textareaRef.current?.focus();
    });
  };

  const keycapVisualState = !engineReady
    ? engineStatus === "loading" || engineStatus === "downloading"
      ? "busy"
      : "off"
    : isRecording
      ? "listening"
      : isTranscribing
        ? "busy"
        : "ready";

  const isListening = keycapVisualState === "listening";
  const isOff = keycapVisualState === "off";
  const isBusy = keycapVisualState === "busy";
  const keycapClass = [
    "wk-keycap !cursor-default",
    isListening ? "wk-keycap--listening" : "",
    isOff ? "wk-keycap--off" : "",
    isBusy ? "wk-keycap--busy" : "",
  ]
    .filter(Boolean)
    .join(" ");

  const meterPercent = Math.round(level * 100);
  const inlineError = recordingError ?? deviceError ?? micSettingsError;

  const renderLiveStatus = () => {
    if (!engineReady && engineStatus !== "error") {
      const text =
        engineStatus === "downloading"
          ? `Preparing the speech engine (${downloadPercent}%). Dictation enables as soon as it is ready.`
          : "Preparing the speech engine. Dictation enables as soon as it is ready.";
      return (
        <p className="flex items-start gap-2.5 text-[13px] text-mist">
          <span
            aria-hidden="true"
            className="mt-1.5 h-2 w-2 shrink-0 rounded-full bg-blue"
          />
          <span>{text}</span>
        </p>
      );
    }

    if (isRecording) {
      return (
        <p className="flex items-start gap-2.5 text-[13px] font-medium text-ink">
          <span
            aria-hidden="true"
            className="mt-1.5 h-2 w-2 shrink-0 rounded-full bg-cyan"
          />
          <span>
            Listening.{" "}
            {recordingMode === "toggle"
              ? `Press ${toggleLabel} when you finish.`
              : `Release ${pttLabel} when you finish.`}
          </span>
        </p>
      );
    }

    if (isTranscribing) {
      return (
        <p className="flex items-start gap-2.5 text-[13px] font-medium text-ink">
          <span
            aria-hidden="true"
            className="mt-1.5 h-2 w-2 shrink-0 rounded-full bg-blue"
          />
          <span>Transcribing…</span>
        </p>
      );
    }

    if (tryOutcome === "success") {
      return (
        <p className="flex items-start gap-2.5 text-[13px] font-medium text-ink">
          <span
            aria-hidden="true"
            className="mt-1.5 h-2 w-2 shrink-0 rounded-full"
            style={{ backgroundColor: "#22C55E" }}
          />
          <span>That is all there is to it.</span>
        </p>
      );
    }

    if (tryOutcome === "empty" && !recordingError) {
      return (
        <p className="flex items-start gap-2.5 text-[13px] text-mist">
          <span
            aria-hidden="true"
            className="mt-1.5 h-2 w-2 shrink-0 rounded-full bg-mist"
          />
          <span>
            Nothing was heard. Check the microphone above and try again.
          </span>
        </p>
      );
    }

    if (wasCancelled) {
      return (
        <p className="flex items-start gap-2.5 text-[13px] text-mist">
          <span
            aria-hidden="true"
            className="mt-1.5 h-2 w-2 shrink-0 rounded-full bg-mist"
          />
          <span>Cancelled. Hold {pttLabel} and try again.</span>
        </p>
      );
    }

    if (engineReady) {
      return (
        <p className="text-[13px] text-mist">
          Hold {pttLabel} to speak. Your words will appear in the box above.
        </p>
      );
    }

    return null;
  };

  return (
    <div className="grid w-full grid-cols-[minmax(0,52ch)_1fr] items-center gap-10">
      <div className="flex max-w-[52ch] flex-col gap-3">
        <h1
          ref={headingRef}
          tabIndex={-1}
          className="font-display text-2xl font-semibold leading-[1.25] tracking-[-0.015em] text-ink outline-none"
        >
          Try it out
        </h1>

        <div className="space-y-2.5">
          <div>
            <label
              htmlFor="welcome-mic-select"
              className="block text-[13px] font-medium text-ink"
            >
              Microphone
            </label>
            <select
              id="welcome-mic-select"
              value={selectedDevice}
              onChange={(e) => {
                onSelectAudioDevice(e.target.value);
                refocusTextarea();
              }}
              onKeyDown={(e) => {
                if (e.key === "Enter") {
                  refocusTextarea();
                }
              }}
              className="mt-1.5 w-full rounded-[9px] border border-rim bg-deck px-3 py-1.5 text-sm text-ink"
            >
              {audioDevices.map((dev) => (
                <option key={dev.value || "__default"} value={dev.value}>
                  {dev.label}
                </option>
              ))}
              {hasSavedAudioDevice ? (
                <option value={selectedDevice}>
                  {selectedDevice} (not connected)
                </option>
              ) : null}
            </select>
          </div>

          <div className="flex items-center gap-3">
            <span className="shrink-0 text-xs text-mist">Input level</span>
            <div
              role="meter"
              aria-label="Microphone input level"
              aria-valuemin={0}
              aria-valuemax={100}
              aria-valuenow={meterPercent}
              className="h-1.5 flex-1 overflow-hidden rounded-full border border-rim/60 bg-deck"
            >
              <div
                className="h-full rounded-full transition-[width] duration-75"
                style={{
                  width: `${meterPercent}%`,
                  background: isRecording
                    ? "var(--brand-stroke-h)"
                    : "var(--color-rim)",
                }}
              />
            </div>
          </div>
        </div>

        <textarea
          ref={textareaRef}
          rows={3}
          disabled={!engineReady}
          aria-label="Dictation test area"
          placeholder={`Hold ${pttLabel}, say something, and release`}
          className="w-full resize-none rounded-[9px] border border-rim bg-deck/55 px-3.5 py-2.5 text-sm leading-relaxed text-ink placeholder:text-mist select-text disabled:cursor-not-allowed disabled:opacity-55"
        />

        <div aria-live="polite" className="min-h-[22px]">
          {renderLiveStatus()}
        </div>

        {inlineError ? (
          <div
            role="alert"
            className="flex items-center justify-between gap-3 rounded-xl border border-bad/40 bg-bad/10 px-3.5 py-2.5 text-[13px] text-ink"
          >
            <span className="min-w-0 leading-snug">
              {friendlyErrorMessage(inlineError)}
            </span>
            {recordingError ? (
              <button
                type="button"
                onClick={onOpenMicrophoneSettings}
                className="wk-btn-ghost shrink-0 !px-3 !py-1.5 !text-xs"
              >
                Open microphone settings
              </button>
            ) : null}
          </div>
        ) : engineStatus === "error" ? (
          <div
            role="alert"
            className="flex items-center justify-between gap-3 rounded-xl border border-bad/40 bg-bad/10 px-3.5 py-2.5 text-[13px] text-ink"
          >
            <span className="min-w-0 leading-snug">
              {friendlyErrorMessage(
                engineError ?? "Could not load the speech engine.",
              )}
            </span>
            <button
              type="button"
              disabled={engineIsPending}
              onClick={onRetryLoad}
              className="wk-btn-ghost shrink-0 !px-3 !py-1.5 !text-xs"
            >
              {engineIsPending ? "Trying again…" : "Try again"}
            </button>
          </div>
        ) : null}
      </div>

      <div
        aria-hidden="true"
        onMouseDown={(e) => e.preventDefault()}
        className="relative grid h-[230px] w-full place-items-center"
      >
        <div className="pointer-events-none absolute inset-0 flex items-center justify-center gap-[7px]">
          {WAVEFORM_BAR_BASE.map((base, idx) => {
            const barLevel = levels[idx] ?? 0;
            const heightPx =
              isListening && !reducedMotion
                ? 8 + base * (20 + barLevel * 105)
                : 6 + base * 22;

            return (
              <span
                key={idx}
                className="w-[5px] rounded-[3px] transition-[height,opacity] duration-75"
                style={{
                  height: `${Math.round(heightPx)}px`,
                  background: isListening
                    ? "var(--brand-stroke)"
                    : "var(--color-blue)",
                  opacity: isListening ? 1 : isOff ? 0.2 : 0.55,
                }}
              />
            );
          })}
        </div>

        <div className={keycapClass}>
          <span className={`wk-keycap-label ${keycapFontClass(pttLabel)}`}>
            {pttLabel}
          </span>
        </div>
      </div>
    </div>
  );
}
