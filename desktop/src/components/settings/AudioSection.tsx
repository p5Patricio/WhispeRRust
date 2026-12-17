import type { AudioDeviceOption, WhispeRRustConfig } from "../../types/engine";
import { ToggleSwitch } from "./ToggleSwitch";

interface AudioSectionProps {
  draft: WhispeRRustConfig;
  audioDevices: AudioDeviceOption[];
  updateDraft: (updater: (prev: WhispeRRustConfig) => WhispeRRustConfig) => void;
}

export function AudioSection({
  draft,
  audioDevices,
  updateDraft,
}: AudioSectionProps) {
  const hasSavedAudioDevice =
    draft.audio.device.trim() !== "" &&
    !audioDevices.some((dev) => dev.value === draft.audio.device);

  return (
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
  );
}
