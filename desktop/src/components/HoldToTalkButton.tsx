interface HoldToTalkButtonProps {
  isRecording: boolean;
  disabled: boolean;
  onPressStart: () => void;
  onPressEnd: () => void;
}

export function HoldToTalkButton({
  isRecording,
  disabled,
  onPressStart,
  onPressEnd,
}: HoldToTalkButtonProps) {
  const label = disabled
    ? "Hold to Talk (Engine Not Ready)"
    : isRecording
      ? "Recording — Release to Stop"
      : "Hold to Talk";

  return (
    <button
      type="button"
      disabled={disabled}
      aria-pressed={isRecording}
      onPointerDown={(event) => {
        if (!disabled && event.button === 0) {
          onPressStart();
        }
      }}
      onPointerUp={onPressEnd}
      onPointerLeave={onPressEnd}
      onPointerCancel={onPressEnd}
      className={`flex w-full cursor-pointer items-center justify-center gap-2 rounded-xl border px-3.5 py-2.5 text-xs font-semibold tracking-wide transition-colors focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-emerald-400 disabled:cursor-not-allowed disabled:opacity-50 ${
        isRecording && !disabled
          ? "border-rose-500/60 bg-rose-500/20 text-rose-200 hover:bg-rose-500/25"
          : "border-emerald-500/35 bg-emerald-500/15 text-emerald-200 hover:bg-emerald-500/25"
      }`}
    >
      <span
        className={`h-2 w-2 rounded-full ${
          disabled
            ? "bg-zinc-500"
            : isRecording
              ? "animate-pulse bg-rose-400"
              : "bg-emerald-400"
        }`}
      />
      {label}
    </button>
  );
}
