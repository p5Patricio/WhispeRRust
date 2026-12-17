import { EngineStatusBadge } from "./components/EngineStatusBadge";
import { GameModeToggle } from "./components/GameModeToggle";
import { HistoryCard } from "./components/HistoryCard";
import { HoldToTalkButton } from "./components/HoldToTalkButton";
import { HotkeyHint } from "./components/HotkeyHint";
import { RecordingIndicator } from "./components/RecordingIndicator";
import { TranscriptCard } from "./components/TranscriptCard";
import { useEngine } from "./hooks/useEngine";
import { useHistory } from "./hooks/useHistory";
import { useRecording } from "./hooks/useRecording";

export function App() {
  const {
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

  const canLoadEngine = (status === "stopped" || status === "error") && !gameMode;
  const activeError = error ?? recordingError;

  return (
    <main className="flex h-screen flex-col gap-3 overflow-y-auto bg-[#0b0c0f] p-4 text-zinc-100 select-none">
      <header className="flex items-center justify-between gap-2 pb-1">
        <div className="flex items-center gap-2">
          <span className="h-2.5 w-2.5 rounded-sm bg-emerald-400 shadow-[0_0_10px_rgba(52,211,153,0.6)]" />
          <h1 className="text-base font-semibold tracking-tight text-zinc-100">
            WhispeRRust
          </h1>
        </div>
        <EngineStatusBadge status={status} model={model} gpu={gpu} />
      </header>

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

      <HistoryCard
        entries={historyEntries}
        isLoading={isHistoryLoading}
        isClearing={isHistoryClearing}
        error={historyError}
        onClear={() => void clearHistory()}
      />
    </main>
  );
}

export default App;
