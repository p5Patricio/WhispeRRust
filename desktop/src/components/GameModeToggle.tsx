interface GameModeToggleProps {
  enabled: boolean;
  pending: boolean;
  onToggle: (nextEnabled: boolean) => void;
}

export function GameModeToggle({ enabled, pending, onToggle }: GameModeToggleProps) {
  return (
    <div className="flex items-center justify-between gap-2 text-[13px] font-medium">
      <span className="text-ink">Game Mode</span>
      <button
        type="button"
        role="switch"
        aria-checked={enabled}
        aria-label="Game Mode"
        title="Unload the model and free the GPU"
        disabled={pending}
        onClick={() => onToggle(!enabled)}
        className={`relative inline-flex h-5 w-9 shrink-0 cursor-pointer items-center rounded-full border transition-colors disabled:cursor-not-allowed disabled:opacity-50 ${
          enabled
            ? "border-blue bg-[#1E6FFF]/20"
            : "border-rim bg-deck"
        }`}
      >
        <span
          aria-hidden="true"
          className={`inline-block h-3.5 w-3.5 rounded-full transition-transform ${
            enabled
              ? "translate-x-4 bg-cyan"
              : "translate-x-0.5 bg-mist"
          }`}
        />
      </button>
    </div>
  );
}
