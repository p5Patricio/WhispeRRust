interface GameModeToggleProps {
  enabled: boolean;
  pending: boolean;
  onToggle: (nextEnabled: boolean) => void;
}

export function GameModeToggle({ enabled, pending, onToggle }: GameModeToggleProps) {
  return (
    <div className="flex items-center justify-between gap-3 rounded-xl border border-white/[0.08] bg-[#13161c] px-3.5 py-3">
      <div className="min-w-0">
        <div className="flex items-center gap-2">
          <span className="text-sm font-medium text-zinc-100">Game Mode</span>
          {enabled ? (
            <span className="rounded bg-amber-500/15 px-1.5 py-0.5 font-mono text-[10px] font-medium uppercase tracking-wider text-amber-300">
              VRAM Free
            </span>
          ) : null}
        </div>
        <p className="mt-0.5 text-xs text-zinc-400">
          Release GPU VRAM immediately
        </p>
      </div>

      <button
        type="button"
        role="switch"
        aria-checked={enabled}
        aria-label="Game Mode"
        disabled={pending}
        onClick={() => onToggle(!enabled)}
        className={`relative inline-flex h-6 w-11 shrink-0 cursor-pointer items-center rounded-full border transition-colors focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-amber-400 disabled:cursor-not-allowed disabled:opacity-50 ${
          enabled
            ? "border-amber-400/50 bg-amber-500"
            : "border-white/10 bg-zinc-700/80"
        }`}
      >
        <span
          className={`inline-block h-4 w-4 transform rounded-full bg-white shadow-sm transition-transform ${
            enabled ? "translate-x-6" : "translate-x-1"
          }`}
        />
      </button>
    </div>
  );
}
