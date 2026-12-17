import { useEffect, useState } from "react";
import type { HotkeyFieldErrors } from "../types/engine";
import { type SettingsTab, useSettings } from "../hooks/useSettings";
import { keyboardEventToHotkeyToken } from "../utils/hotkeyCapture";

const TABS: { id: SettingsTab; label: string }[] = [
  { id: "model", label: "Model" },
  { id: "audio", label: "Audio" },
  { id: "hotkeys", label: "Hotkeys" },
  { id: "overlay", label: "Overlay" },
  { id: "system", label: "System" },
];

const MODEL_LABELS: Record<string, string> = {
  auto: "Auto",
  tiny: "Tiny",
  base: "Base",
  small: "Small",
  medium: "Medium",
  "large-v1": "Large v1",
  "large-v2": "Large v2",
  "large-v3": "Large v3",
  "large-v3-turbo": "Large v3 Turbo",
};

const DEVICE_OPTIONS = [
  { value: "auto", label: "Auto (detect GPU)" },
  { value: "cuda", label: "CUDA (NVIDIA GPU)" },
  { value: "cpu", label: "CPU" },
];

const LANGUAGE_OPTIONS = [
  { value: "", label: "Auto-detect" },
  { value: "es", label: "Spanish (es)" },
  { value: "en", label: "English (en)" },
  { value: "pt", label: "Portuguese (pt)" },
  { value: "fr", label: "French (fr)" },
  { value: "de", label: "German (de)" },
  { value: "it", label: "Italian (it)" },
];

const OVERLAY_POSITION_OPTIONS = [
  { value: "top-left", label: "Top left" },
  { value: "top-right", label: "Top right" },
  { value: "bottom-left", label: "Bottom left" },
  { value: "bottom-right", label: "Bottom right" },
];

type HotkeyFieldKey = keyof HotkeyFieldErrors;

interface ToggleSwitchProps {
  checked: boolean;
  label: string;
  onChange: (next: boolean) => void;
}

function ToggleSwitch({ checked, label, onChange }: ToggleSwitchProps) {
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

export function SettingsView() {
  const [activeTab, setActiveTab] = useState<SettingsTab>("model");
  const [capturingField, setCapturingField] = useState<HotkeyFieldKey | null>(
    null,
  );
  const [captureWarning, setCaptureWarning] = useState<string | null>(null);

  const {
    draft,
    toggleText,
    autostart,
    modelsOverview,
    audioDevices,
    systemInfo,
    hotkeyErrors,
    isLoading,
    isSaving,
    loadError,
    saveError,
    saveOutcome,
    didSave,
    updateDraft,
    setToggleText,
    setAutostart,
    save,
    resetDraft,
    reload,
    openConfigFolder,
    restartApp,
  } = useSettings(true);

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

  const handleReset = () => {
    setCapturingField(null);
    setCaptureWarning(null);
    resetDraft();
  };

  const handleTabChange = (tab: SettingsTab) => {
    setCapturingField(null);
    setCaptureWarning(null);
    setActiveTab(tab);
  };

  const selectedModelInfo = draft
    ? modelsOverview?.models.find((m) => m.name === draft.model.name)
    : undefined;
  const resolvedModelName = draft
    ? draft.model.name === "auto"
      ? (modelsOverview?.auto_resolved_model ?? "small")
      : draft.model.name
    : "small";
  const isSelectedModelDownloaded = selectedModelInfo?.downloaded ?? false;

  const hasCustomLanguage =
    draft !== null &&
    !LANGUAGE_OPTIONS.some((opt) => opt.value === draft.transcription.language);

  const hasSavedAudioDevice =
    draft !== null &&
    draft.audio.device.trim() !== "" &&
    !audioDevices.some((dev) => dev.value === draft.audio.device);

  const hotkeyRows: {
    key: HotkeyFieldKey;
    label: string;
    hint: string;
    value: string;
    error: string | null;
    placeholder?: string;
    onChange: (next: string) => void;
  }[] = draft
    ? [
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
      ]
    : [];

  return (
    <div className="grid h-full min-h-0 grid-rows-[auto_1fr_auto]">
      <header className="flex items-center justify-between gap-4 border-b border-rim px-7 py-[18px]">
        <div className="flex items-baseline gap-3">
          <h1 className="font-display text-[17px] font-semibold tracking-[-0.01em] text-ink">
            Settings
          </h1>
          <span className="text-[13px] text-mist">
            Configure model, microphone, hotkeys, and overlay
          </span>
        </div>
      </header>

      <div className="grid min-h-0 grid-cols-[172px_1fr] overflow-hidden">
        <div
          role="tablist"
          aria-label="Settings sections"
          aria-orientation="vertical"
          className="flex flex-col gap-1 border-r border-rim p-4"
        >
          {TABS.map((tab) => {
            const active = activeTab === tab.id;
            return (
              <button
                key={tab.id}
                id={`settings-tab-${tab.id}`}
                type="button"
                role="tab"
                aria-selected={active}
                aria-controls={`settings-panel-${tab.id}`}
                onClick={() => handleTabChange(tab.id)}
                className={`cursor-pointer rounded-lg px-3 py-2 text-left text-sm font-medium transition-colors ${
                  active
                    ? "bg-deck text-ink shadow-[inset_2px_0_0_var(--color-cyan)]"
                    : "text-mist hover:bg-deck/60 hover:text-ink"
                }`}
              >
                {tab.label}
              </button>
            );
          })}
        </div>

        <section
          id={`settings-panel-${activeTab}`}
          role="tabpanel"
          aria-labelledby={`settings-tab-${activeTab}`}
          className="min-h-0 overflow-y-auto px-7 py-6"
        >
          {isLoading ? (
            <div className="flex h-full items-center justify-center rounded-xl border border-rim bg-deck/45 p-6">
              <p className="text-sm text-mist">Loading settings…</p>
            </div>
          ) : loadError ? (
            <div className="flex h-full flex-col items-center justify-center gap-3 rounded-xl border border-bad/40 bg-bad/10 p-6 text-center">
              <p className="text-sm text-ink">{loadError}</p>
              <button
                type="button"
                onClick={() => void reload()}
                className="wk-btn-ghost"
              >
                Retry
              </button>
            </div>
          ) : draft ? (
            <div className="flex max-w-[560px] flex-col gap-4 pb-2">
              {activeTab === "model" ? (
                <>
                  <div className="space-y-4 rounded-xl border border-rim bg-deck/45 p-5">
                    <div>
                      <label
                        htmlFor="settings-model-name"
                        className="block text-sm font-medium text-ink"
                      >
                        Whisper model
                      </label>
                      <select
                        id="settings-model-name"
                        value={draft.model.name}
                        onChange={(e) =>
                          updateDraft((prev) => ({
                            ...prev,
                            model: { ...prev.model, name: e.target.value },
                          }))
                        }
                        className="mt-2 w-full rounded-[9px] border border-rim bg-night px-3 py-2 text-sm text-ink"
                      >
                        {(modelsOverview?.models ?? []).map((item) => {
                          const baseLabel = MODEL_LABELS[item.name] ?? item.name;
                          const statusLabel = item.downloaded
                            ? "downloaded"
                            : "will download";
                          const detail =
                            item.name === "auto" && modelsOverview
                              ? `${modelsOverview.auto_resolved_model} · ${statusLabel}`
                              : statusLabel;
                          return (
                            <option key={item.name} value={item.name}>
                              {baseLabel} ({detail})
                            </option>
                          );
                        })}
                      </select>
                      <p className="mt-1.5 text-[13px] text-mist">
                        Larger models improve bilingual accuracy; smaller models load faster.
                      </p>

                      <div className="mt-3 flex items-center gap-2.5 rounded-lg border border-rim bg-night/70 px-3 py-2 text-[13px]">
                        <span
                          aria-hidden="true"
                          className={`h-2 w-2 shrink-0 rounded-full ${
                            isSelectedModelDownloaded ? "bg-ok" : "bg-warn"
                          }`}
                        />
                        <span className="font-medium text-ink">
                          {draft.model.name === "auto"
                            ? `Auto (${resolvedModelName})`
                            : resolvedModelName}
                        </span>
                        <span className="text-mist">
                          {isSelectedModelDownloaded
                            ? "· Downloaded and ready"
                            : "· Downloads on next model load"}
                        </span>
                      </div>
                    </div>

                    <div className="border-t border-rim/70 pt-4">
                      <label
                        htmlFor="settings-model-device"
                        className="block text-sm font-medium text-ink"
                      >
                        Compute device
                      </label>
                      <select
                        id="settings-model-device"
                        value={draft.model.device.toLowerCase()}
                        onChange={(e) =>
                          updateDraft((prev) => ({
                            ...prev,
                            model: { ...prev.model, device: e.target.value },
                          }))
                        }
                        className="mt-2 w-full rounded-[9px] border border-rim bg-night px-3 py-2 text-sm text-ink"
                      >
                        {DEVICE_OPTIONS.map((opt) => (
                          <option key={opt.value} value={opt.value}>
                            {opt.label}
                          </option>
                        ))}
                      </select>
                      <p className="mt-1.5 text-[13px] text-mist">
                        Auto uses your NVIDIA GPU when available and falls back to CPU.
                      </p>
                    </div>
                  </div>

                  <div className="space-y-4 rounded-xl border border-rim bg-deck/45 p-5">
                    <div>
                      <label
                        htmlFor="settings-transcription-language"
                        className="block text-sm font-medium text-ink"
                      >
                        Transcription language
                      </label>
                      <select
                        id="settings-transcription-language"
                        value={draft.transcription.language}
                        onChange={(e) =>
                          updateDraft((prev) => ({
                            ...prev,
                            transcription: {
                              ...prev.transcription,
                              language: e.target.value,
                            },
                          }))
                        }
                        className="mt-2 w-full rounded-[9px] border border-rim bg-night px-3 py-2 text-sm text-ink"
                      >
                        {LANGUAGE_OPTIONS.map((opt) => (
                          <option key={opt.value} value={opt.value}>
                            {opt.label}
                          </option>
                        ))}
                        {hasCustomLanguage ? (
                          <option value={draft.transcription.language}>
                            {draft.transcription.language}
                          </option>
                        ) : null}
                      </select>
                      <p className="mt-1.5 text-[13px] text-mist">
                        Auto-detect works best when mixing Spanish and English.
                      </p>
                    </div>

                    <div className="border-t border-rim/70 pt-4">
                      <label
                        htmlFor="settings-transcription-prompt"
                        className="block text-sm font-medium text-ink"
                      >
                        Initial prompt
                      </label>
                      <textarea
                        id="settings-transcription-prompt"
                        rows={3}
                        value={draft.transcription.prompt}
                        onChange={(e) =>
                          updateDraft((prev) => ({
                            ...prev,
                            transcription: {
                              ...prev.transcription,
                              prompt: e.target.value,
                            },
                          }))
                        }
                        className="mt-2 w-full resize-none rounded-[9px] border border-rim bg-night px-3 py-2 text-sm leading-relaxed text-ink select-text"
                      />
                      <p className="mt-1.5 text-[13px] text-mist">
                        Optional words, names, or technical terms to bias recognition.
                      </p>
                    </div>
                  </div>
                </>
              ) : null}

              {activeTab === "audio" ? (
                <div className="space-y-4 rounded-xl border border-rim bg-deck/45 p-5">
                  <div>
                    <label
                      htmlFor="settings-audio-device"
                      className="block text-sm font-medium text-ink"
                    >
                      Input microphone
                    </label>
                    <select
                      id="settings-audio-device"
                      value={draft.audio.device}
                      onChange={(e) =>
                        updateDraft((prev) => ({
                          ...prev,
                          audio: { ...prev.audio, device: e.target.value },
                        }))
                      }
                      className="mt-2 w-full rounded-[9px] border border-rim bg-night px-3 py-2 text-sm text-ink"
                    >
                      {audioDevices.map((dev) => (
                        <option key={dev.value || "__default"} value={dev.value}>
                          {dev.label}
                        </option>
                      ))}
                      {hasSavedAudioDevice ? (
                        <option value={draft.audio.device}>
                          {draft.audio.device} (not connected)
                        </option>
                      ) : null}
                    </select>
                    <p className="mt-1.5 text-[13px] text-mist">
                      Choose which microphone WhispeRRust listens to while dictating.
                    </p>
                  </div>

                  <div className="flex items-center justify-between gap-4 border-t border-rim/70 pt-4">
                    <div className="min-w-0">
                      <span className="block text-sm font-medium text-ink">
                        Notification sounds
                      </span>
                      <p className="mt-0.5 text-[13px] text-mist">
                        Play short tones when dictation starts, finishes, or cancels.
                      </p>
                    </div>
                    <ToggleSwitch
                      checked={draft.audio.notification_sounds}
                      label="Notification sounds"
                      onChange={(next) =>
                        updateDraft((prev) => ({
                          ...prev,
                          audio: { ...prev.audio, notification_sounds: next },
                        }))
                      }
                    />
                  </div>
                </div>
              ) : null}

              {activeTab === "hotkeys" ? (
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
                              <p className="mt-0.5 text-[13px] text-mist">
                                {row.hint}
                              </p>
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
                                className={
                                  isCapturing ? "wk-btn-primary" : "wk-btn-ghost"
                                }
                              >
                                {isCapturing ? "Cancel" : "Capture"}
                              </button>
                            </div>
                          </div>

                          {row.error ? (
                            <p
                              role="alert"
                              className="mt-2 text-[13px] text-bad"
                            >
                              {row.error}
                            </p>
                          ) : null}
                        </div>
                      );
                    })}
                  </div>
                </div>
              ) : null}

              {activeTab === "overlay" ? (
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
              ) : null}

              {activeTab === "system" ? (
                <div className="space-y-4">
                  <div className="flex items-center justify-between gap-4 rounded-xl border border-rim bg-deck/45 p-5">
                    <div className="min-w-0">
                      <span className="block text-sm font-medium text-ink">
                        Start WhispeRRust with Windows
                      </span>
                      <p className="mt-0.5 text-[13px] text-mist">
                        Launch automatically in the system tray when you sign in.
                      </p>
                    </div>
                    <ToggleSwitch
                      checked={autostart}
                      label="Start WhispeRRust with Windows"
                      onChange={setAutostart}
                    />
                  </div>

                  <div className="space-y-4 rounded-xl border border-rim bg-deck/45 p-5">
                    <div className="flex items-center justify-between gap-2">
                      <div>
                        <span className="block text-sm font-medium text-ink">
                          App version
                        </span>
                        <p className="mt-0.5 text-[13px] text-mist">
                          Installed WhispeRRust desktop release.
                        </p>
                      </div>
                      <span className="font-mono text-sm text-ink">
                        {systemInfo?.version ?? "—"}
                      </span>
                    </div>

                    <div className="border-t border-rim/70 pt-4">
                      <div className="flex items-center justify-between gap-3">
                        <div>
                          <span className="block text-sm font-medium text-ink">
                            Configuration file
                          </span>
                          <p className="mt-0.5 text-[13px] text-mist">
                            Local TOML file storing your preferences and hotkeys.
                          </p>
                        </div>
                        <button
                          type="button"
                          onClick={() => void openConfigFolder()}
                          className="wk-btn-ghost shrink-0"
                        >
                          Open folder
                        </button>
                      </div>
                      <p className="mt-2.5 break-all rounded-[9px] border border-rim bg-night px-3 py-2 font-mono text-xs text-mist select-text">
                        {systemInfo?.config_path || "Unavailable"}
                      </p>
                    </div>
                  </div>
                </div>
              ) : null}
            </div>
          ) : null}
        </section>
      </div>

      <footer className="flex flex-col gap-2.5 border-t border-rim bg-night px-7 py-3.5">
        {saveError ? (
          <div
            role="alert"
            className="rounded-xl border border-bad/40 bg-bad/10 px-4 py-2 text-[13px] text-ink"
          >
            {saveError}
          </div>
        ) : null}

        {didSave ? (
          <div
            role="status"
            className={`flex flex-col gap-1.5 rounded-xl border px-4 py-2.5 text-[13px] text-ink ${
              saveOutcome && saveOutcome.restart_required.length > 0
                ? "border-warn/40 bg-warn/10"
                : "border-ok/40 bg-ok/10"
            }`}
          >
            {saveOutcome && saveOutcome.restart_required.length > 0 ? (
              <div className="flex items-center justify-between gap-3">
                <p className="leading-snug">
                  Restart required for:{" "}
                  <span className="font-semibold">
                    {saveOutcome.restart_required.join(", ")}
                  </span>
                  .
                </p>
                <button
                  type="button"
                  onClick={() => void restartApp()}
                  className="wk-btn-primary shrink-0"
                >
                  Restart now
                </button>
              </div>
            ) : (
              <p>Settings saved.</p>
            )}
            {saveOutcome && saveOutcome.next_load_changes.length > 0 ? (
              <p className="text-[12.5px] text-mist">
                {saveOutcome.next_load_changes.join(", ")} changes apply on the next model load.
              </p>
            ) : null}
          </div>
        ) : null}

        <div className="flex items-center justify-end gap-2.5">
          <button
            type="button"
            disabled={!draft || isLoading || isSaving}
            onClick={handleReset}
            className="wk-btn-ghost"
          >
            Reset
          </button>
          <button
            type="button"
            disabled={!draft || isLoading || isSaving}
            onClick={() => void save()}
            className="wk-btn-primary"
          >
            {isSaving ? "Saving…" : "Save changes"}
          </button>
        </div>
      </footer>
    </div>
  );
}
