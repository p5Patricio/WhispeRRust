interface RecordingIndicatorProps {
  isRecording: boolean;
  disabled: boolean;
  cancelled?: boolean;
}

export function RecordingIndicator({
  isRecording,
  disabled,
  cancelled = false,
}: RecordingIndicatorProps) {
  const showCancelled = !disabled && !isRecording && cancelled;
  const stateLabel = disabled
    ? "Paused in Game Mode"
    : isRecording
      ? "Listening"
      : showCancelled
        ? "Cancelled"
        : "Standby";

  return (
    <div className="flex items-center justify-between rounded-xl border border-rim bg-deck px-3.5 py-2.5">
      <div className="flex items-center gap-2.5">
        <span
          aria-hidden="true"
          className={`inline-flex h-2 w-2 rounded-full ${
            disabled
              ? "bg-mist/50"
              : isRecording
                ? "bg-cyan"
                : showCancelled
                  ? "bg-warn"
                  : "bg-ok"
          }`}
        />
        <span className="text-[13px] font-medium text-ink">{stateLabel}</span>
      </div>
      <span className="text-xs text-mist">
        {disabled ? "Off" : isRecording ? "Live" : showCancelled ? "Cancelled" : "Ready"}
      </span>
    </div>
  );
}
