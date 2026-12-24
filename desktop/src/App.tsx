import { useEffect, useState } from "react";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { EngineStatusBadge, type StatusTone } from "./components/EngineStatusBadge";
import { HistoryCard } from "./components/HistoryCard";
import {
  HoldToTalkButton,
  type KeycapVisualState,
} from "./components/HoldToTalkButton";
import { formatHotkey, HotkeyHint } from "./components/HotkeyHint";
import {
  type PendingNavigationTarget,
  SettingsView,
} from "./components/SettingsView";
import {
  type AppView,
  isSettingsView,
  Sidebar,
} from "./components/Sidebar";
import { TranscriptCard } from "./components/TranscriptCard";
import { WelcomeTour } from "./components/welcome/WelcomeTour";
import { useAppConfig } from "./hooks/useAppConfig";
import { useEngine } from "./hooks/useEngine";
import { useGpuMemory } from "./hooks/useGpuMemory";
import { useHistory } from "./hooks/useHistory";
import { useRecording } from "./hooks/useRecording";
import { useSettings } from "./hooks/useSettings";
import type { TranscriptEntry } from "./types/engine";
import {
  formatElapsed,
  formatModelName,
  friendlyErrorMessage,
} from "./utils/formatters";

interface DictatePresentation {
  tone: StatusTone;
  statusLabel: string;
  statusSubtitle: string | null;
  keycapState: KeycapVisualState;
  heading: string;
  body: string;
  showLoadCta: boolean;
}

export function App() {
  const [activeView, setActiveView] = useState<AppView>("dictate");
  const [pendingNavigation, setPendingNavigation] =
    useState<PendingNavigationTarget | null>(null);
  const [tourDismissed, setTourDismissed] = useState<boolean>(false);
  const [manualTourOpen, setManualTourOpen] = useState<boolean>(false);

  const {
    status,
    model,
    gpu,
    error,
    downloadProgress,
    gameMode,
    lastTranscript,
    finalTranscriptCount,
    lastFinalHadText,
    hasResolvedStatus,
    isPending,
    loadEngine,
    toggleGameMode,
    beginNewUtterance,
  } = useEngine();

  const {
    isRecording,
    isTranscribing,
    recordingMode,
    elapsedSeconds,
    wasCancelled,
    recordingError,
    startRecording,
    stopRecording,
    clearRecordingError,
  } = useRecording({
    engineReady: status === "ready",
    finalTranscriptCount,
    onRecordingStart: beginNewUtterance,
  });

  const {
    entries: historyEntries,
    isLoading: isHistoryLoading,
    isClearing: isHistoryClearing,
    historyError,
    clearHistory,
  } = useHistory();

  const {
    isLoaded: configLoaded,
    firstRun,
    audioDevice,
    hotkeys,
    configuredModel,
  } = useAppConfig();
  const isTourOpen = configLoaded && (manualTourOpen || (firstRun && !tourDismissed));
  const gpuMemory = useGpuMemory(!isTourOpen && activeView === "dictate", status);
  const settingsOpen = configLoaded && !isTourOpen && isSettingsView(activeView);
  const settings = useSettings(settingsOpen);

  useEffect(() => {
    if (!settings.isDirty) {
      setPendingNavigation(null);
    }
  }, [settings.isDirty]);

  useEffect(() => {
    let cancelled = false;
    let unlisten: UnlistenFn | undefined;

    async function subscribe() {
      try {
        const fn = await listen("open-settings", () => {
          if (!cancelled) {
            setManualTourOpen(false);
            setPendingNavigation(null);
            setActiveView("model");
          }
        });
        if (cancelled) {
          fn();
        } else {
          unlisten = fn;
        }
      } catch {
        // Ignore outside Tauri runtime.
      }
    }

    void subscribe();

    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, []);

  const pttLabel = formatHotkey(hotkeys.ptt) || "F9";
  const toggleLabel = formatHotkey(hotkeys.toggle) || "F10";
  const cancelLabel = hotkeys.cancel.trim() ? formatHotkey(hotkeys.cancel) : "";

  const cleanModel = formatModelName(model ?? configuredModel);
  const downloadPercent = Math.max(
    0,
    Math.min(100, Math.round(downloadProgress?.percent ?? 0)),
  );
  const downloadModel = formatModelName(downloadProgress?.model ?? cleanModel);
  const formatMb = (bytes: number) => (bytes / (1024 * 1024)).toFixed(1);

  const getDictatePresentation = (): DictatePresentation => {
    if (status === "stopped") {
      return {
        tone: "mist",
        statusLabel: "Model not loaded",
        statusSubtitle: gameMode
          ? gpu === false
            ? "Game Mode is on: memory is free"
            : "Game Mode is on: the GPU is free"
          : "Load the model to start dictating",
        keycapState: "off",
        heading: "Load the model to start dictating",
        body: `Loading takes a moment. ${pttLabel} works as soon as it is ready.`,
        showLoadCta: true,
      };
    }

    if (status === "downloading") {
      const sizeText = downloadProgress?.total_bytes
        ? `${formatMb(downloadProgress.downloaded_bytes)} of ${formatMb(downloadProgress.total_bytes)} MB · ${downloadPercent}%`
        : `${downloadPercent}%`;
      return {
        tone: "blue",
        statusLabel: `Preparing ${downloadModel}`,
        statusSubtitle: sizeText,
        keycapState: "busy",
        heading: `Preparing ${downloadModel}…`,
        body: "Downloading weights for offline dictation. Ready in a moment.",
        showLoadCta: false,
      };
    }

    if (status === "loading") {
      return {
        tone: "blue",
        statusLabel: "Preparing",
        statusSubtitle: `Loading ${cleanModel} into memory`,
        keycapState: "busy",
        heading: `Preparing ${cleanModel}…`,
        body: `Loading the speech engine. ${pttLabel} works as soon as it is ready.`,
        showLoadCta: false,
      };
    }

    if (status === "error") {
      return {
        tone: "bad",
        statusLabel: "Model error",
        statusSubtitle: "Select Load model to try again",
        keycapState: "off",
        heading: "Could not load the model",
        body: friendlyErrorMessage(
          error ?? "The speech engine stopped unexpectedly. Select Load model to try again.",
        ),
        showLoadCta: true,
      };
    }

    if (isRecording) {
      const isToggle = recordingMode === "toggle";
      const cancelNote = cancelLabel ? ` Press ${cancelLabel} to discard it.` : "";
      return {
        tone: "cyan",
        statusLabel: isToggle ? "Recording" : "Listening",
        statusSubtitle: formatElapsed(elapsedSeconds),
        keycapState: "listening",
        heading: isToggle ? "Recording…" : "Listening…",
        body: isToggle
          ? `Press ${toggleLabel} to paste the text.${cancelNote}`
          : `Release ${pttLabel} to paste the text.${cancelNote}`,
        showLoadCta: false,
      };
    }

    if (isTranscribing) {
      return {
        tone: "blue",
        statusLabel: "Transcribing",
        statusSubtitle: "Finishing up",
        keycapState: "busy",
        heading: "Transcribing…",
        body: "Turning your speech into text.",
        showLoadCta: false,
      };
    }

    if (wasCancelled) {
      return {
        tone: "mist",
        statusLabel: "Cancelled",
        statusSubtitle: "Recording discarded",
        keycapState: "ready",
        heading: `Hold ${pttLabel} and speak`,
        body: "Recording was discarded. Hold the key again whenever you are ready.",
        showLoadCta: false,
      };
    }

    return {
      tone: "ok",
      statusLabel: "Ready to dictate",
      statusSubtitle: "Text is pasted where your cursor is",
      keycapState: "ready",
      heading: `Hold ${pttLabel} and speak`,
      body: "Release the key and your words appear in the app you are using.",
      showLoadCta: false,
    };
  };

  const presentation = getDictatePresentation();

  const latestHistoryEntry = historyEntries[0];
  const fallbackHistoryTranscript: TranscriptEntry | null = latestHistoryEntry
    ? {
        text: latestHistoryEntry.text,
        receivedAt: latestHistoryEntry.timestamp,
        receivedAtMs: new Date(latestHistoryEntry.timestamp).getTime(),
      }
    : null;
  const displayedTranscript = lastTranscript ?? fallbackHistoryTranscript;

  const nonFatalRecordingError =
    status !== "error" && recordingError
      ? friendlyErrorMessage(recordingError)
      : null;

  const handleSelectView = (nextView: AppView) => {
    if (nextView === activeView) {
      setPendingNavigation(null);
      return;
    }
    if (
      isSettingsView(activeView) &&
      !isSettingsView(nextView) &&
      settings.isDirty
    ) {
      setPendingNavigation(nextView);
      return;
    }
    setPendingNavigation(null);
    setActiveView(nextView);
  };

  const handleOpenWelcomeTour = () => {
    if (isSettingsView(activeView) && settings.isDirty) {
      setPendingNavigation("welcome");
      return;
    }
    setPendingNavigation(null);
    setManualTourOpen(true);
  };

  const handleDiscardAndNavigate = () => {
    const target = pendingNavigation;
    settings.resetDraft();
    setPendingNavigation(null);
    if (target === "welcome") {
      setManualTourOpen(true);
    } else if (target) {
      setActiveView(target);
    }
  };

  const handleSaveAndNavigate = async () => {
    const target = pendingNavigation;
    const saved = await settings.save();
    setPendingNavigation(null);
    if (!saved || !target) {
      return;
    }
    if (target === "welcome") {
      setManualTourOpen(true);
    } else {
      setActiveView(target);
    }
  };

  const handleExitWelcomeTour = (reason: "complete" | "skip") => {
    setTourDismissed(true);
    setManualTourOpen(false);
    if (reason === "complete") {
      setActiveView("dictate");
    }
  };

  if (!configLoaded) {
    return <div className="h-screen w-screen bg-night" />;
  }

  if (isTourOpen) {
    return (
      <WelcomeTour
        isFirstRun={firstRun}
        engineStatus={status}
        hasResolvedEngineStatus={hasResolvedStatus}
        engineModel={model}
        configuredModel={configuredModel}
        gpu={gpu}
        engineError={error}
        downloadProgress={downloadProgress}
        engineIsPending={isPending}
        loadEngine={loadEngine}
        isRecording={isRecording}
        isTranscribing={isTranscribing}
        recordingMode={recordingMode}
        wasCancelled={wasCancelled}
        recordingError={recordingError}
        finalTranscriptCount={finalTranscriptCount}
        lastFinalHadText={lastFinalHadText}
        clearRecordingError={clearRecordingError}
        hotkeys={hotkeys}
        configuredAudioDevice={audioDevice}
        onExit={handleExitWelcomeTour}
      />
    );
  }

  return (
    <div className="grid h-screen w-screen grid-cols-[220px_1fr] overflow-hidden bg-night text-ink select-none">
      <Sidebar
        activeView={activeView}
        onSelectView={handleSelectView}
        status={status}
        model={model}
        configuredModel={configuredModel}
        gpu={gpu}
        gpuMemory={gpuMemory}
        gameMode={gameMode}
        isPending={isPending}
        onToggleGameMode={(next) => void toggleGameMode(next)}
      />

      <main className="min-h-0 min-w-0 overflow-hidden">
        {activeView === "dictate" ? (
          <div className="grid h-full min-h-0 grid-rows-[auto_1fr_auto]">
            <header className="flex items-center justify-between gap-4 border-b border-rim px-7 py-[18px]">
              <EngineStatusBadge
                tone={presentation.tone}
                label={presentation.statusLabel}
                subtitle={presentation.statusSubtitle}
              />

              {status === "downloading" ? (
                <div className="flex w-52 shrink-0 flex-col gap-1.5">
                  <div className="flex items-center justify-between text-xs text-mist tabular-nums">
                    <span>Downloading {downloadModel}</span>
                    <span>{downloadPercent}%</span>
                  </div>
                  <div
                    role="progressbar"
                    aria-label={`Downloading ${downloadModel}`}
                    aria-valuemin={0}
                    aria-valuemax={100}
                    aria-valuenow={downloadPercent}
                    className="h-1.5 w-full overflow-hidden rounded-full bg-deck"
                  >
                    <div
                      className="h-full rounded-full transition-[width] duration-150 ease-out"
                      style={{
                        width: `${downloadPercent}%`,
                        background: "var(--brand-stroke-h)",
                      }}
                    />
                  </div>
                </div>
              ) : presentation.showLoadCta ? (
                <button
                  type="button"
                  disabled={isPending}
                  onClick={() => void loadEngine()}
                  className="wk-btn-primary shrink-0"
                >
                  {isPending ? "Loading…" : "Load model"}
                </button>
              ) : null}
            </header>

            <section className="relative flex min-h-0 flex-col items-center justify-center gap-[22px] px-7 py-2.5">
              <HoldToTalkButton
                keyLabel={pttLabel}
                visualState={presentation.keycapState}
                isRecording={isRecording}
                disabled={status !== "ready"}
                onPressStart={() => void startRecording()}
                onPressEnd={() => void stopRecording()}
              />

              <div className="max-w-[52ch] text-center">
                <h1 className="mb-1.5 font-display text-2xl font-semibold leading-[1.25] tracking-[-0.01em] text-ink">
                  {presentation.heading}
                </h1>
                <p className="text-mist">{presentation.body}</p>
                <HotkeyHint hotkeys={hotkeys} />
              </div>

              {nonFatalRecordingError ? (
                <div
                  role="alert"
                  className="flex max-w-[56ch] items-center justify-between gap-3 rounded-xl border border-bad/40 bg-bad/10 px-4 py-2 text-[13px] text-ink"
                >
                  <span>{nonFatalRecordingError}</span>
                  <div className="flex shrink-0 items-center gap-2">
                    <button
                      type="button"
                      onClick={() => handleSelectView("model")}
                      className="cursor-pointer rounded-md border border-rim bg-deck px-2.5 py-1 text-xs font-medium text-ink hover:bg-rim/50"
                    >
                      Open settings
                    </button>
                    <button
                      type="button"
                      onClick={clearRecordingError}
                      className="cursor-pointer rounded-md px-2 py-1 text-xs text-mist hover:text-ink"
                    >
                      Dismiss
                    </button>
                  </div>
                </div>
              ) : null}
            </section>

            <TranscriptCard
              transcript={displayedTranscript}
              onOpenHistory={() => handleSelectView("history")}
            />
          </div>
        ) : activeView === "history" ? (
          <HistoryCard
            entries={historyEntries}
            isLoading={isHistoryLoading}
            isClearing={isHistoryClearing}
            error={historyError}
            onClear={() => void clearHistory()}
          />
        ) : isSettingsView(activeView) ? (
          <SettingsView
            section={activeView}
            settings={settings}
            pendingNavigation={pendingNavigation}
            onSaveAndNavigate={handleSaveAndNavigate}
            onDiscardAndNavigate={handleDiscardAndNavigate}
            onShowWelcomeTour={handleOpenWelcomeTour}
          />
        ) : null}
      </main>
    </div>
  );
}

export default App;
