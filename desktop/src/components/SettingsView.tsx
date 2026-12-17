import { useEffect, useState } from "react";
import type { HistoryEntry, HotkeyFieldErrors } from "../types/engine";
import { type SettingsTab, useSettings } from "../hooks/useSettings";
import { keyboardEventToHotkeyToken } from "../utils/hotkeyCapture";
import { HistoryCard } from "./HistoryCard";

interface SettingsViewProps {
  historyEntries: HistoryEntry[];
  isHistoryLoading: boolean;
  isHistoryClearing: boolean;
  historyError: string | null;
  onClearHistory: () => void;
  onBack: () => void;
}

const TABS: { id: SettingsTab; label: string }[] = [
  { id: "model", label: "Model" },
  { id: "audio", label: "Audio" },
  { id: "hotkeys", label: "Hotkeys" },
  { id: "overlay", label: "Overlay" },
  { id: "history", label: "History" },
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
  { value: "bottom-right", label: "Bottom right" },
  { value: "bottom-left", label: "Bottom left" },
  { value: "top-right", label: "Top right" },
  { value: "top-left", label: "Top left" },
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
      className={`relative inline-flex h-5 w-9 shrink-0 cursor-pointer items-center rounded-full border transition-colors focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-emerald-400 ${
        checked
          ? "border-emerald-400/50 bg-emerald-500"
          : "border-white/10 bg-zinc-700/80"
      }`}
    >
      <span
        className={`inline-block h-3.5 w-3.5 transform rounded-full bg-white shadow-sm transition-transform ${
          checked ? "translate-x-4.5" : "translate-x-0.5"
        }`}
      />
    </button>
  );
}

export function SettingsView({
  historyEntries,
  isHistoryLoading,
  isHistoryClearing,
  historyError,
  onClearHistory,
  onBack,
}: SettingsViewProps) {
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

  const handleCancel = () => {
    setCapturingField(null);
    resetDraft();
    onBack();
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
          hint: "Hold this key while speaking.",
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
          label: "Toggle",
          hint: "Press once to start, press again to stop.",
          value: toggleText,
          error: hotkeyErrors.toggle,
          onChange: (next) => setToggleText(next),
        },
        {
          key: "cancel",
          label: "Cancel recording",
          hint: "Discard active recording (leave empty to disable).",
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
          label: "Load / unload model",
          hint: "Toggle Game Mode (leave empty to disable).",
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
    <main className="flex h-screen flex-col gap-3 bg-[#0b0c0f] p-4 text-zinc-100 select-none">
      <header className="flex items-center justify-between gap-2 pb-1">
        <div className="flex items-center gap-2">
          <span className="h-2.5 w-2.5 rounded-sm bg-emerald-400 shadow-[0_0_10px_rgba(52,211,153,0.6)]" />
          <h1 className="text-base font-semibold tracking-tight text-zinc-100">
            Settings
          </h1>
        </div>
        <button
          type="button"
          onClick={handleCancel}
          className="cursor-pointer rounded-lg border border-white/[0.08] bg-white/[0.04] px-2.5 py-1 text-xs font-medium text-zinc-300 transition-colors hover:bg-white/[0.08]"
        >
          Back
        </button>
      </header>

      <nav
        aria-label="Settings sections"
        className="grid grid-cols-6 gap-1 rounded-xl border border-white/[0.08] bg-[#13161c] p-1"
      >
        {TABS.map((tab) => {
          const active = activeTab === tab.id;
          return (
            <button
              key={tab.id}
              type="button"
              onClick={() => handleTabChange(tab.id)}
              className={`cursor-pointer rounded-lg py-1.5 text-[11px] font-medium transition-colors ${
                active
                  ? "bg-white/[0.1] text-zinc-100 shadow-xs"
                  : "text-zinc-400 hover:bg-white/[0.04] hover:text-zinc-200"
              }`}
            >
              {tab.label}
            </button>
          );
        })}
      </nav>

      <section className="flex min-h-0 flex-1 flex-col overflow-y-auto pr-0.5">
        {isLoading ? (
          <div className="flex flex-1 items-center justify-center rounded-xl border border-white/[0.08] bg-[#13161c] p-4">
            <p className="text-xs text-zinc-400">Loading settings...</p>
          </div>
        ) : loadError ? (
          <div className="flex flex-1 flex-col items-center justify-center gap-3 rounded-xl border border-rose-500/30 bg-rose-500/10 p-4 text-center">
            <p className="text-xs text-rose-200">{loadError}</p>
            <button
              type="button"
              onClick={() => void reload()}
              className="cursor-pointer rounded-lg border border-white/10 bg-white/[0.06] px-3 py-1.5 text-xs font-medium text-zinc-100 hover:bg-white/[0.1]"
            >
              Retry
            </button>
          </div>
        ) : draft ? (
          <>
            {activeTab === "model" ? (
              <div className="flex flex-col gap-3">
                <div className="rounded-xl border border-white/[0.08] bg-[#13161c] p-3.5">
                  <label
                    htmlFor="settings-model-name"
                    className="block text-xs font-medium text-zinc-200"
                  >
                    Whisper model
                  </label>
                  <p className="mt-0.5 text-[11px] text-zinc-400">
                    Larger models improve Spanglish accuracy; smaller models
                    load faster.
                  </p>
                  <select
                    id="settings-model-name"
                    value={draft.model.name}
                    onChange={(e) =>
                      updateDraft((prev) => ({
                        ...prev,
                        model: { ...prev.model, name: e.target.value },
                      }))
                    }
                    className="mt-2 w-full rounded-lg border border-white/[0.1] bg-[#0b0c0f] px-2.5 py-2 text-xs text-zinc-100 outline-none focus:border-emerald-500/60"
                  >
                    {(modelsOverview?.models ?? []).map((item) => {
                      const baseLabel = MODEL_LABELS[item.name] ?? item.name;
                      const statusLabel = item.downloaded
                        ? "downloaded"
                        : "will download";
                      const detail =
                        item.name === "auto" && modelsOverview
                          ? `${modelsOverview.auto_resolved_model} — ${statusLabel}`
                          : statusLabel;
                      return (
                        <option key={item.name} value={item.name}>
                          {baseLabel} ({detail})
                        </option>
                      );
                    })}
                  </select>

                  <div className="mt-2.5 flex items-center gap-2 rounded-lg border border-white/[0.06] bg-white/[0.02] px-2.5 py-2">
                    <span
                      className={`h-2 w-2 shrink-0 rounded-full ${
                        isSelectedModelDownloaded
                          ? "bg-emerald-400"
                          : "bg-amber-400"
                      }`}
                    />
                    <div className="min-w-0 text-[11px]">
                      <span className="font-medium text-zinc-200">
                        {draft.model.name === "auto"
                          ? `Auto (${resolvedModelName})`
                          : resolvedModelName}
                      </span>
                      <span className="text-zinc-400">
                        {" · "}
                        {isSelectedModelDownloaded
                          ? "Downloaded and ready"
                          : "Will download on next model load"}
                      </span>
                    </div>
                  </div>
                </div>

                <div className="rounded-xl border border-white/[0.08] bg-[#13161c] p-3.5">
                  <label
                    htmlFor="settings-model-device"
                    className="block text-xs font-medium text-zinc-200"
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
                    className="mt-2 w-full rounded-lg border border-white/[0.1] bg-[#0b0c0f] px-2.5 py-2 text-xs text-zinc-100 outline-none focus:border-emerald-500/60"
                  >
                    {DEVICE_OPTIONS.map((opt) => (
                      <option key={opt.value} value={opt.value}>
                        {opt.label}
                      </option>
                    ))}
                  </select>
                </div>

                <div className="rounded-xl border border-white/[0.08] bg-[#13161c] p-3.5">
                  <label
                    htmlFor="settings-transcription-language"
                    className="block text-xs font-medium text-zinc-200"
                  >
                    Transcription language
                  </label>
                  <p className="mt-0.5 text-[11px] text-zinc-400">
                    Auto-detect works best for bilingual Spanish/English
                    dictation.
                  </p>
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
                    className="mt-2 w-full rounded-lg border border-white/[0.1] bg-[#0b0c0f] px-2.5 py-2 text-xs text-zinc-100 outline-none focus:border-emerald-500/60"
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

                  <label
                    htmlFor="settings-transcription-prompt"
                    className="mt-3 block text-xs font-medium text-zinc-200"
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
                    className="mt-1.5 w-full resize-none rounded-lg border border-white/[0.1] bg-[#0b0c0f] px-2.5 py-2 text-xs leading-relaxed text-zinc-100 outline-none select-text focus:border-emerald-500/60"
                  />
                </div>
              </div>
            ) : null}

            {activeTab === "audio" ? (
              <div className="flex flex-col gap-3">
                <div className="rounded-xl border border-white/[0.08] bg-[#13161c] p-3.5">
                  <label
                    htmlFor="settings-audio-device"
                    className="block text-xs font-medium text-zinc-200"
                  >
                    Input microphone
                  </label>
                  <p className="mt-0.5 text-[11px] text-zinc-400">
                    Choose the microphone used for dictation capture.
                  </p>
                  <select
                    id="settings-audio-device"
                    value={draft.audio.device}
                    onChange={(e) =>
                      updateDraft((prev) => ({
                        ...prev,
                        audio: { ...prev.audio, device: e.target.value },
                      }))
                    }
                    className="mt-2 w-full rounded-lg border border-white/[0.1] bg-[#0b0c0f] px-2.5 py-2 text-xs text-zinc-100 outline-none focus:border-emerald-500/60"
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
                </div>

                <div className="flex items-center justify-between gap-3 rounded-xl border border-white/[0.08] bg-[#13161c] px-3.5 py-3">
                  <div className="min-w-0">
                    <span className="text-xs font-medium text-zinc-200">
                      Notification sounds
                    </span>
                    <p className="mt-0.5 text-[11px] text-zinc-400">
                      Play tones on start, stop, ready, and errors.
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
              <div className="flex flex-col gap-2.5">
                {captureWarning ? (
                  <p className="rounded-lg border border-amber-500/30 bg-amber-500/10 px-3 py-1.5 text-[11px] text-amber-200">
                    {captureWarning}
                  </p>
                ) : null}

                {hotkeyRows.map((row) => {
                  const isCapturing = capturingField === row.key;
                  return (
                    <div
                      key={row.key}
                      className="rounded-xl border border-white/[0.08] bg-[#13161c] px-3.5 py-2.5"
                    >
                      <div className="flex items-center justify-between gap-2">
                        <div className="min-w-0">
                          <label
                            htmlFor={`hotkey-${row.key}`}
                            className="block text-xs font-medium text-zinc-200"
                          >
                            {row.label}
                          </label>
                          <p className="text-[11px] text-zinc-400">
                            {row.hint}
                          </p>
                        </div>

                        <div className="flex shrink-0 items-center gap-1.5">
                          <input
                            id={`hotkey-${row.key}`}
                            type="text"
                            value={isCapturing ? "Press a key…" : row.value}
                            readOnly={isCapturing}
                            placeholder={row.placeholder}
                            onChange={(e) => row.onChange(e.target.value)}
                            className={`w-28 rounded-lg border bg-[#0b0c0f] px-2 py-1 text-center font-mono text-xs outline-none select-text ${
                              isCapturing
                                ? "border-sky-400 text-sky-300"
                                : row.error
                                  ? "border-rose-500/70 text-rose-200"
                                  : "border-white/[0.1] text-zinc-100 focus:border-emerald-500/60"
                            }`}
                          />
                          <button
                            type="button"
                            onClick={() => {
                              setCaptureWarning(null);
                              setCapturingField(isCapturing ? null : row.key);
                            }}
                            className={`cursor-pointer rounded-lg border px-2.5 py-1 text-[11px] font-medium transition-colors ${
                              isCapturing
                                ? "border-sky-400/50 bg-sky-500/15 text-sky-200"
                                : "border-white/[0.08] bg-white/[0.04] text-zinc-300 hover:bg-white/[0.08]"
                            }`}
                          >
                            {isCapturing ? "Cancel" : "Capture"}
                          </button>
                        </div>
                      </div>

                      {row.error ? (
                        <p
                          role="alert"
                          className="mt-1.5 text-[11px] text-rose-300"
                        >
                          {row.error}
                        </p>
                      ) : null}
                    </div>
                  );
                })}
              </div>
            ) : null}

            {activeTab === "overlay" ? (
              <div className="flex flex-col gap-3">
                <div className="flex items-center justify-between gap-3 rounded-xl border border-white/[0.08] bg-[#13161c] px-3.5 py-3">
                  <div className="min-w-0">
                    <span className="text-xs font-medium text-zinc-200">
                      Show status overlay
                    </span>
                    <p className="mt-0.5 text-[11px] text-zinc-400">
                      Floating pill showing recording and transcription state.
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

                <div className="rounded-xl border border-white/[0.08] bg-[#13161c] p-3.5">
                  <label
                    htmlFor="settings-overlay-position"
                    className="block text-xs font-medium text-zinc-200"
                  >
                    Corner position
                  </label>
                  <select
                    id="settings-overlay-position"
                    value={draft.overlay.position}
                    onChange={(e) =>
                      updateDraft((prev) => ({
                        ...prev,
                        overlay: { ...prev.overlay, position: e.target.value },
                      }))
                    }
                    className="mt-2 w-full rounded-lg border border-white/[0.1] bg-[#0b0c0f] px-2.5 py-2 text-xs text-zinc-100 outline-none focus:border-emerald-500/60"
                  >
                    {OVERLAY_POSITION_OPTIONS.map((opt) => (
                      <option key={opt.value} value={opt.value}>
                        {opt.label}
                      </option>
                    ))}
                  </select>

                  <div className="mt-3 flex items-center justify-between">
                    <label
                      htmlFor="settings-overlay-opacity"
                      className="text-xs font-medium text-zinc-200"
                    >
                      Opacity
                    </label>
                    <span className="font-mono text-xs text-zinc-300">
                      {draft.overlay.opacity.toFixed(2)}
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
                    className="mt-1.5 w-full accent-emerald-400"
                  />

                  <div className="mt-3 flex items-center justify-between gap-3">
                    <div>
                      <label
                        htmlFor="settings-overlay-font-size"
                        className="block text-xs font-medium text-zinc-200"
                      >
                        Font size
                      </label>
                      <p className="text-[11px] text-zinc-400">In points.</p>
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
                      className="w-20 rounded-lg border border-white/[0.1] bg-[#0b0c0f] px-2.5 py-1.5 text-center font-mono text-xs text-zinc-100 outline-none focus:border-emerald-500/60"
                    />
                  </div>
                </div>
              </div>
            ) : null}

            {activeTab === "history" ? (
              <div className="flex min-h-0 flex-1 flex-col">
                <HistoryCard
                  entries={historyEntries}
                  isLoading={isHistoryLoading}
                  isClearing={isHistoryClearing}
                  error={historyError}
                  onClear={onClearHistory}
                />
              </div>
            ) : null}

            {activeTab === "system" ? (
              <div className="flex flex-col gap-3">
                <div className="flex items-center justify-between gap-3 rounded-xl border border-white/[0.08] bg-[#13161c] px-3.5 py-3">
                  <div className="min-w-0">
                    <span className="text-xs font-medium text-zinc-200">
                      Start WhispeRRust with Windows
                    </span>
                    <p className="mt-0.5 text-[11px] text-zinc-400">
                      Launch automatically in the system tray on sign-in.
                    </p>
                  </div>
                  <ToggleSwitch
                    checked={autostart}
                    label="Start WhispeRRust with Windows"
                    onChange={setAutostart}
                  />
                </div>

                <div className="rounded-xl border border-white/[0.08] bg-[#13161c] p-3.5">
                  <div className="flex items-center justify-between gap-2 border-b border-white/[0.06] pb-2.5">
                    <span className="text-xs font-medium text-zinc-400">
                      App version
                    </span>
                    <span className="font-mono text-xs text-zinc-200">
                      {systemInfo?.version ?? "—"}
                    </span>
                  </div>

                  <div className="pt-2.5">
                    <div className="flex items-center justify-between gap-2">
                      <span className="text-xs font-medium text-zinc-400">
                        Config file
                      </span>
                      <button
                        type="button"
                        onClick={() => void openConfigFolder()}
                        className="cursor-pointer rounded-md border border-white/[0.08] bg-white/[0.04] px-2 py-0.5 text-[11px] font-medium text-zinc-200 transition-colors hover:bg-white/[0.08]"
                      >
                        Open folder
                      </button>
                    </div>
                    <p className="mt-1.5 break-all rounded-lg border border-white/[0.06] bg-[#0b0c0f] px-2.5 py-1.5 font-mono text-[11px] text-zinc-300 select-text">
                      {systemInfo?.config_path || "Unavailable"}
                    </p>
                  </div>
                </div>
              </div>
            ) : null}
          </>
        ) : null}
      </section>

      {saveError ? (
        <div
          role="alert"
          className="rounded-xl border border-rose-500/30 bg-rose-500/10 px-3 py-2 text-xs text-rose-200"
        >
          {saveError}
        </div>
      ) : null}

      {didSave ? (
        <div
          role="status"
          className="flex flex-col gap-2 rounded-xl border border-emerald-500/30 bg-emerald-500/10 px-3 py-2 text-xs text-emerald-100"
        >
          {saveOutcome && saveOutcome.restart_required.length > 0 ? (
            <div className="flex items-center justify-between gap-2">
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
                className="shrink-0 cursor-pointer rounded-lg border border-emerald-400/50 bg-emerald-500 px-2.5 py-1 text-[11px] font-semibold text-zinc-950 transition-colors hover:bg-emerald-400"
              >
                Restart now
              </button>
            </div>
          ) : (
            <p>Settings saved.</p>
          )}
          {saveOutcome && saveOutcome.next_load_changes.length > 0 ? (
            <p className="text-[11px] text-emerald-200/85">
              {saveOutcome.next_load_changes.join(", ")} changes apply on the
              next model load.
            </p>
          ) : null}
        </div>
      ) : null}

      <footer className="flex items-center justify-end gap-2 border-t border-white/[0.06] pt-2">
        <button
          type="button"
          onClick={handleCancel}
          className="cursor-pointer rounded-xl border border-white/[0.08] bg-white/[0.04] px-3.5 py-2 text-xs font-medium text-zinc-300 transition-colors hover:bg-white/[0.08]"
        >
          Cancel
        </button>
        <button
          type="button"
          disabled={!draft || isLoading || isSaving}
          onClick={() => void save()}
          className="cursor-pointer rounded-xl border border-emerald-500/40 bg-emerald-500/20 px-4 py-2 text-xs font-semibold text-emerald-200 transition-colors hover:bg-emerald-500/30 disabled:cursor-not-allowed disabled:opacity-50"
        >
          {isSaving ? "Saving..." : "Save"}
        </button>
      </footer>
    </main>
  );
}
