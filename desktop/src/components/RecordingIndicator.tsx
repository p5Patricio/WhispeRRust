interface RecordingIndicatorProps {
  isRecording: boolean;
  disabled: boolean;
}

export function RecordingIndicator({ isRecording, disabled }: RecordingIndicatorProps) {
  const stateLabel = disabled
    ? "Paused (Game Mode)"
    : isRecording
      ? "Recording audio..."
      : "Mic standby";

  return (
    <div className="flex items-center justify-between rounded-xl border border-white/[0.08] bg-[#13161c] px-3.5 py-2.5">
      <div className="flex items-center gap-2.5">
        <span className="relative flex h-2.5 w-2.5 items-center justify-center">
          {isRecording && !disabled ? (
            <span className="absolute inline-flex h-full w-full animate-ping rounded-full bg-rose-400 opacity-75" />
          ) : null}
          <span
            className={`relative inline-flex h-2 w-2 rounded-full ${
              disabled
                ? "bg-zinc-600"
                : isRecording
                  ? "bg-rose-500"
                  : "bg-zinc-500"
            }`}
          />
        </span>
        <span className="text-xs font-medium text-zinc-200">{stateLabel}</span>
      </div>
      <span className="font-mono text-[11px] uppercase tracking-wider text-zinc-500">
        {disabled ? "OFF" : isRecording ? "LIVE" : "IDLE"}
      </span>
    </div>
  );
}
