interface ToggleSwitchProps {
  checked: boolean;
  label: string;
  onChange: (next: boolean) => void;
}

export function ToggleSwitch({ checked, label, onChange }: ToggleSwitchProps) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      onClick={() => onChange(!checked)}
      className={`relative inline-flex h-5 w-9 shrink-0 cursor-pointer items-center rounded-full border transition-colors ${
        checked ? "border-blue bg-[#1E6FFF]/20" : "border-rim bg-deck"
      }`}
    >
      <span
        aria-hidden="true"
        className={`inline-block h-3.5 w-3.5 rounded-full transition-transform ${
          checked ? "translate-x-4 bg-cyan" : "translate-x-0.5 bg-mist"
        }`}
      />
    </button>
  );
}
