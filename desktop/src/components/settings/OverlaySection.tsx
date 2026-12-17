import type { WhispeRRustConfig } from "../../types/engine";
import { ToggleSwitch } from "./ToggleSwitch";

const OVERLAY_POSITION_OPTIONS = [
  { value: "top-left", label: "Top left" },
  { value: "top-right", label: "Top right" },
  { value: "bottom-left", label: "Bottom left" },
  { value: "bottom-right", label: "Bottom right" },
];

interface OverlaySectionProps {
  draft: WhispeRRustConfig;
  updateDraft: (updater: (prev: WhispeRRustConfig) => WhispeRRustConfig) => void;
}

export function OverlaySection({ draft, updateDraft }: OverlaySectionProps) {
  return (
    <div className="space-y-5 rounded-xl border border-rim bg-deck/45 p-5">
      <div className="flex items-center justify-between gap-4">
        <div className="min-w-0">
          <span className="block text-sm font-medium text-ink">
            Show status overlay
          </span>
          <p className="mt-0.5 text-[13px] text-mist">
            Display a floating pill near the screen edge while dictating.
          </p>
        </div>
        <ToggleSwitch
          checked={draft.overlay.enabled}
          label="Show status overlay"
          onChange={(next) =>
            updateDraft((prev) => ({
              ...prev,
              overlay: { ...prev.overlay, enabled: next },
            }))
          }
        />
      </div>

      <div className="border-t border-rim/70 pt-4">
        <span
          id="settings-overlay-position-label"
          className="block text-sm font-medium text-ink"
        >
          Corner position
        </span>
        <div
          role="radiogroup"
          aria-labelledby="settings-overlay-position-label"
          className="mt-2 grid grid-cols-4 gap-1 rounded-[10px] border border-rim bg-night p-1"
        >
          {OVERLAY_POSITION_OPTIONS.map((opt) => {
            const selected = draft.overlay.position === opt.value;
            return (
              <button
                key={opt.value}
                type="button"
                role="radio"
                aria-checked={selected}
                onClick={() =>
                  updateDraft((prev) => ({
                    ...prev,
                    overlay: {
                      ...prev.overlay,
                      position: opt.value,
                    },
                  }))
                }
                className={`cursor-pointer rounded-[7px] px-2 py-1.5 text-[13px] font-medium transition-colors ${
                  selected
                    ? "bg-deck text-ink shadow-[inset_0_0_0_1px_var(--color-cyan)]"
                    : "text-mist hover:text-ink"
                }`}
              >
                {opt.label}
              </button>
            );
          })}
        </div>
        <p className="mt-1.5 text-[13px] text-mist">
          Choose which corner of your primary monitor holds the status pill.
        </p>
      </div>

      <div className="border-t border-rim/70 pt-4">
        <div className="flex items-center justify-between gap-2">
          <label
            htmlFor="settings-overlay-opacity"
            className="text-sm font-medium text-ink"
          >
            Opacity
          </label>
          <span className="font-mono text-[13px] tabular-nums text-ink">
            {Math.round(draft.overlay.opacity * 100)}%
          </span>
        </div>
        <input
          id="settings-overlay-opacity"
          type="range"
          min={0.1}
          max={1.0}
          step={0.05}
          value={draft.overlay.opacity}
          onChange={(e) =>
            updateDraft((prev) => ({
              ...prev,
              overlay: {
                ...prev.overlay,
                opacity: Number(e.target.value),
              },
            }))
          }
          className="mt-2 w-full accent-cyan"
        />
        <p className="mt-1 text-[13px] text-mist">
          Adjust how transparent the floating overlay pill appears.
        </p>
      </div>

      <div className="border-t border-rim/70 pt-4">
        <div className="flex items-center justify-between gap-4">
          <div>
            <label
              htmlFor="settings-overlay-font-size"
              className="block text-sm font-medium text-ink"
            >
              Font size
            </label>
            <p className="mt-0.5 text-[13px] text-mist">
              Text size in points inside the floating overlay pill.
            </p>
          </div>
          <input
            id="settings-overlay-font-size"
            type="number"
            min={8}
            max={72}
            step={1}
            value={draft.overlay.font_size}
            onChange={(e) => {
              const parsed = Number.parseInt(e.target.value, 10);
              updateDraft((prev) => ({
                ...prev,
                overlay: {
                  ...prev.overlay,
                  font_size: Number.isNaN(parsed) ? 0 : parsed,
                },
              }));
            }}
            className="w-20 rounded-[9px] border border-rim bg-night px-2.5 py-1.5 text-center font-mono text-sm tabular-nums text-ink"
          />
        </div>
      </div>
    </div>
  );
}
