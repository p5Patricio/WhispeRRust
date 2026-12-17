import type { ModelsOverview, WhispeRRustConfig } from "../../types/engine";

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

interface ModelSectionProps {
  draft: WhispeRRustConfig;
  modelsOverview: ModelsOverview | null;
  updateDraft: (updater: (prev: WhispeRRustConfig) => WhispeRRustConfig) => void;
}

export function ModelSection({
  draft,
  modelsOverview,
  updateDraft,
}: ModelSectionProps) {
  const selectedModelInfo = modelsOverview?.models.find(
    (m) => m.name === draft.model.name,
  );
  const resolvedModelName =
    draft.model.name === "auto"
      ? (modelsOverview?.auto_resolved_model ?? "small")
      : draft.model.name;
  const isSelectedModelDownloaded = selectedModelInfo?.downloaded ?? false;

  const hasCustomLanguage = !LANGUAGE_OPTIONS.some(
    (opt) => opt.value === draft.transcription.language,
  );

  return (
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
  );
}
