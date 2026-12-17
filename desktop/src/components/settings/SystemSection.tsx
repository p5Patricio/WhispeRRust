import type { SystemInfo } from "../../types/engine";
import { ToggleSwitch } from "./ToggleSwitch";

interface SystemSectionProps {
  autostart: boolean;
  systemInfo: SystemInfo | null;
  setAutostart: (next: boolean) => void;
  openConfigFolder: () => Promise<void>;
}

export function SystemSection({
  autostart,
  systemInfo,
  setAutostart,
  openConfigFolder,
}: SystemSectionProps) {
  return (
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
  );
}
