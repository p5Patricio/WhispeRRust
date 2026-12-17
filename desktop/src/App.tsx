import { useEffect, useState } from "react";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { EngineStatusBadge } from "./components/EngineStatusBadge";
import { GameModeToggle } from "./components/GameModeToggle";
import { HoldToTalkButton } from "./components/HoldToTalkButton";
import { HotkeyHint } from "./components/HotkeyHint";
import { RecordingIndicator } from "./components/RecordingIndicator";
import { SettingsView } from "./components/SettingsView";
import { TranscriptCard } from "./components/TranscriptCard";
import { useEngine } from "./hooks/useEngine";
import { useHistory } from "./hooks/useHistory";
import { useRecording } from "./hooks/useRecording";

type ActiveView = "main" | "settings";

export function App() {
  const [activeView, setActiveView] = useState<ActiveView>("main");

  const {
    status,
    model,
    gpu,
    error,
    downloadProgress,
    gameMode,
    lastTranscript,
    isPending,
    loadEngine,
    toggleGameMode,
    beginNewUtterance,
  } = useEngine();

  const {
    isRecording,
    wasCancelled,
    recordingError,
    startRecording,
    stopRecording,
  } = useRecording({
    engineReady: status === "ready",
    onRecordingStart: beginNewUtterance,
  });

  const {
    entries: historyEntries,
    isLoading: isHistoryLoading,
    isClearing: isHistoryClearing,
    historyError,
    clearHistory,
  } = useHistory();

  useEffect(() => {
    let cancelled = false;
    let unlisten: UnlistenFn | undefined;

    async function subscribe() {
      try {
        const fn = await listen("open-settings", () => {
          if (!cancelled) {
            setActiveView("settings");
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

  if (activeView === "settings") {
    return (
      <SettingsView
        historyEntries={historyEntries}
        isHistoryLoading={isHistoryLoading}
        isHistoryClearing={isHistoryClearing}
        historyError={historyError}
        onClearHistory={() => void clearHistory()}
        onBack={() => setActiveView("main")}
      />
    );
  }

  const canLoadEngine = (status === "stopped" || status === "error") && !gameMode;
  const activeError = error ?? recordingError;
  const downloadPercent = Math.max(
    0,
    Math.min(100, Math.round(downloadProgress?.percent ?? 0)),
  );
  const downloadModel = downloadProgress?.model ?? model ?? "model";
  const formatMb = (bytes: number) => (bytes / (1024 * 1024)).toFixed(1);

  return (
    <main className="flex h-screen flex-col gap-3 overflow-y-auto bg-[#0b0c0f] p-4 text-zinc-100 select-none">
      <header className="flex items-center justify-between gap-2 pb-1">
        <div className="flex items-center gap-2">
          <span className="h-2.5 w-2.5 rounded-sm bg-emerald-400 shadow-[0_0_10px_rgba(52,211,153,0.6)]" />
          <h1 className="text-base font-semibold tracking-tight text-zinc-100">
            WhispeRRust
          </h1>
        </div>
        <div className="flex items-center gap-2">
          <EngineStatusBadge
            status={status}
            model={model}
            gpu={gpu}
            percent={downloadProgress?.percent ?? null}
          />
          <button
            type="button"
            onClick={() => setActiveView("settings")}
            className="cursor-pointer rounded-lg border border-white/[0.08] bg-white/[0.04] px-2.5 py-1 text-xs font-medium text-zinc-300 transition-colors hover:bg-white/[0.08]"
          >
            Settings
          </button>
        </div>
      </header>

      {status === "downloading" ? (
        <section
          aria-label="Model download progress"
          className="rounded-xl border border-sky-500/25 bg-[#13161c] px-3.5 py-2.5"
        >
          <div className="flex items-center justify-between gap-2 text-xs">
            <span className="font-medium text-sky-200">
              Downloading {downloadModel}…
            </span>
            <span className="font-mono text-sky-300">
              {downloadProgress?.total_bytes
                ? `${formatMb(downloadProgress.downloaded_bytes)} / ${formatMb(downloadProgress.total_bytes)} MB · `
                : ""}
              {downloadPercent}%
            </span>
          </div>
          <div
            role="progressbar"
            aria-label={`Downloading ${downloadModel}`}
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={downloadPercent}
            className="mt-2 h-1.5 w-full overflow-hidden rounded-full bg-zinc-800"
          >
            <div
              className="h-full rounded-full bg-sky-400 transition-[width] duration-150 ease-out"
              style={{ width: `${downloadPercent}%` }}
            />
          </div>
        </section>
      ) : null}

      <RecordingIndicator
        isRecording={isRecording}
        disabled={gameMode}
        cancelled={wasCancelled}
      />

      <HoldToTalkButton
        isRecording={isRecording}
        disabled={status !== "ready"}
        onPressStart={() => void startRecording()}
        onPressEnd={() => void stopRecording()}
      />

      <HotkeyHint />

      <GameModeToggle
        enabled={gameMode}
        pending={isPending}
        onToggle={toggleGameMode}
      />

      {canLoadEngine ? (
        <button
          type="button"
          disabled={isPending}
          onClick={() => void loadEngine()}
          className="w-full cursor-pointer rounded-xl border border-emerald-500/30 bg-emerald-500/10 px-3.5 py-2 text-xs font-medium text-emerald-300 transition-colors hover:bg-emerald-500/20 disabled:cursor-not-allowed disabled:opacity-50"
        >
          {isPending ? "Working..." : "Load Engine"}
        </button>
      ) : null}

      {activeError ? (
        <div
          role="alert"
          className="whitespace-pre-line rounded-xl border border-rose-500/30 bg-rose-500/10 px-3.5 py-2 text-xs text-rose-200"
        >
          {activeError}
        </div>
      ) : null}

      <TranscriptCard transcript={lastTranscript} />
    </main>
  );
}

export default App;
