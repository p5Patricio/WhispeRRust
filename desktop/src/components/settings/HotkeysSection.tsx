import { useEffect, useState } from "react";
import type { HotkeyFieldErrors, WhispeRRustConfig } from "../../types/engine";
import { keyboardEventToHotkeyToken } from "../../utils/hotkeyCapture";

type HotkeyFieldKey = keyof HotkeyFieldErrors;

interface HotkeysSectionProps {
  draft: WhispeRRustConfig;
  toggleText: string;
  hotkeyErrors: HotkeyFieldErrors;
  updateDraft: (updater: (prev: WhispeRRustConfig) => WhispeRRustConfig) => void;
  setToggleText: (next: string) => void;
  resetSignal: number;
}

export function HotkeysSection({
  draft,
  toggleText,
  hotkeyErrors,
  updateDraft,
  setToggleText,
  resetSignal,
}: HotkeysSectionProps) {
  const [capturingField, setCapturingField] = useState<HotkeyFieldKey | null>(
    null,
  );
  const [captureWarning, setCaptureWarning] = useState<string | null>(null);

  useEffect(() => {
    setCapturingField(null);
    setCaptureWarning(null);
  }, [resetSignal]);

  useEffect(() => {
    if (!capturingField) {
      return;
    }

    const onKeyDown = (event: KeyboardEvent) => {
      event.preventDefault();
      event.stopPropagation();

      const token = keyboardEventToHotkeyToken(event);
      if (!token) {
        return;
      }

      setCaptureWarning(null);
      if (capturingField === "toggle") {
        setToggleText(token);
      } else {
        const target = capturingField;
        updateDraft((prev) => ({
          ...prev,
          hotkeys: {
            ...prev.hotkeys,
            [target]: token,
          },
        }));
      }
      setCapturingField(null);
    };

    window.addEventListener("keydown", onKeyDown, true);
    return () => {
      window.removeEventListener("keydown", onKeyDown, true);
    };
  }, [capturingField, setToggleText, updateDraft]);

  const hotkeyRows: {
    key: HotkeyFieldKey;
    label: string;
    hint: string;
    value: string;
    error: string | null;
    placeholder?: string;
    onChange: (next: string) => void;
  }[] = [
    {
      key: "ptt",
      label: "Push-to-Talk",
      hint: "Hold this key while speaking and release to paste.",
      value: draft.hotkeys.ptt,
      error: hotkeyErrors.ptt,
      onChange: (next) =>
        updateDraft((prev) => ({
          ...prev,
          hotkeys: { ...prev.hotkeys, ptt: next },
        })),
    },
    {
      key: "toggle",
      label: "Hands-free toggle",
      hint: "Press once to start dictating and press again to stop.",
      value: toggleText,
      error: hotkeyErrors.toggle,
      onChange: (next) => setToggleText(next),
    },
    {
      key: "cancel",
      label: "Cancel dictation",
      hint: "Discard the current recording without pasting. Leave empty to disable.",
      value: draft.hotkeys.cancel,
      error: hotkeyErrors.cancel,
      placeholder: "Off",
      onChange: (next) =>
        updateDraft((prev) => ({
          ...prev,
          hotkeys: { ...prev.hotkeys, cancel: next },
        })),
    },
    {
      key: "load_model_key",
      label: "Toggle Game Mode",
      hint: "Load or unload the speech model globally. Leave empty to disable.",
      value: draft.hotkeys.load_model_key,
      error: hotkeyErrors.load_model_key,
      placeholder: "Off",
      onChange: (next) =>
        updateDraft((prev) => ({
          ...prev,
          hotkeys: { ...prev.hotkeys, load_model_key: next },
        })),
    },
  ];

  return (
    <div className="flex flex-col gap-3">
      {captureWarning ? (
        <p className="rounded-xl border border-warn/40 bg-warn/10 px-4 py-2.5 text-[13px] text-ink">
          {captureWarning}
        </p>
      ) : null}

      <div className="divide-y divide-rim/70 rounded-xl border border-rim bg-deck/45">
        {hotkeyRows.map((row) => {
          const isCapturing = capturingField === row.key;
          return (
            <div key={row.key} className="px-5 py-4">
              <div className="flex items-center justify-between gap-4">
                <div className="min-w-0">
                  <label
                    htmlFor={`hotkey-${row.key}`}
                    className="block text-sm font-medium text-ink"
                  >
                    {row.label}
                  </label>
                  <p className="mt-0.5 text-[13px] text-mist">{row.hint}</p>
                </div>

                <div className="flex shrink-0 items-center gap-2">
                  <input
                    id={`hotkey-${row.key}`}
                    type="text"
                    value={isCapturing ? "Press key…" : row.value}
                    readOnly={isCapturing}
                    placeholder={row.placeholder}
                    onChange={(e) => row.onChange(e.target.value)}
                    className={`w-28 rounded-[8px] border border-b-[3px] bg-night px-2.5 py-1.5 text-center font-mono text-[13px] font-semibold select-text ${
                      isCapturing
                        ? "border-cyan text-cyan shadow-[0_0_16px_rgba(0,229,255,0.2)]"
                        : row.error
                          ? "border-bad text-bad"
                          : "border-rim text-ink"
                    }`}
                  />
                  <button
                    type="button"
                    onClick={() => {
                      setCaptureWarning(null);
                      setCapturingField(isCapturing ? null : row.key);
                    }}
                    className={isCapturing ? "wk-btn-primary" : "wk-btn-ghost"}
                  >
                    {isCapturing ? "Cancel" : "Capture"}
                  </button>
                </div>
              </div>

              {row.error ? (
                <p role="alert" className="mt-2 text-[13px] text-bad">
                  {row.error}
                </p>
              ) : null}
            </div>
          );
        })}
      </div>
    </div>
  );
}
