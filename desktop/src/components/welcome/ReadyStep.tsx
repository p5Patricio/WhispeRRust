import type { RefObject } from "react";
import logoUrl from "../../assets/logo.svg";
import type { HotkeysConfig } from "../../types/engine";
import { friendlyErrorMessage } from "../../utils/formatters";
import { formatHotkey } from "../HotkeyHint";
import { ToggleSwitch } from "../settings/ToggleSwitch";

export interface ReadyStepProps {
  hotkeys: HotkeysConfig;
  gpu: boolean | null;
  autostart: boolean;
  autostartError: string | null;
  onToggleAutostart: (next: boolean) => void;
  headingRef: RefObject<HTMLHeadingElement | null>;
}

export function ReadyStep({
  hotkeys,
  gpu,
  autostart,
  autostartError,
  onToggleAutostart,
  headingRef,
}: ReadyStepProps) {
  const toggleLabel = formatHotkey(hotkeys.toggle) || "F10";
  const cancelLabel = hotkeys.cancel.trim() ? formatHotkey(hotkeys.cancel) : "";
  const memoryPhrase = gpu === false ? "memory" : "GPU memory";

  return (
    <div className="grid w-full grid-cols-[minmax(0,52ch)_1fr] items-center gap-10">
      <div className="max-w-[52ch]">
        <h1
          ref={headingRef}
          tabIndex={-1}
          className="font-display text-[26px] font-semibold leading-[1.2] tracking-[-0.015em] text-ink outline-none"
        >
          You are set
        </h1>

        <ul className="mt-5 space-y-3 text-sm text-mist">
          <li className="flex items-start gap-3">
            <kbd className="wk-kbd mt-0.5 shrink-0">{toggleLabel}</kbd>
            <span>
              Press once for hands-free dictation, and press again to paste.
            </span>
          </li>

          {cancelLabel ? (
            <li className="flex items-start gap-3">
              <kbd className="wk-kbd mt-0.5 shrink-0">{cancelLabel}</kbd>
              <span>Press while recording to cancel without pasting.</span>
            </li>
          ) : null}

          <li className="flex items-start gap-3">
            <span
              aria-hidden="true"
              className="mt-0.5 flex h-6 w-6 shrink-0 items-center justify-center rounded-md border border-rim bg-deck text-ink"
            >
              <svg
                viewBox="0 0 24 24"
                fill="none"
                stroke="currentColor"
                strokeWidth="1.8"
                strokeLinecap="round"
                strokeLinejoin="round"
                className="h-3.5 w-3.5"
              >
                <rect x="3" y="4" width="18" height="13" rx="2" />
                <path d="M8 20h8M12 17v3" />
              </svg>
            </span>
            <span>
              Closing this window keeps WhispeRRust in the system tray. Turn on
              Game Mode there to free {memoryPhrase}.
            </span>
          </li>
        </ul>

        <div className="mt-5 flex items-center justify-between gap-4 rounded-xl border border-rim bg-deck/45 px-4 py-3.5">
          <div className="min-w-0">
            <span className="block text-sm font-medium text-ink">
              Start WhispeRRust with Windows
            </span>
            <p className="mt-0.5 text-[13px] text-mist">
              Launch in the system tray when you sign in.
            </p>
          </div>
          <ToggleSwitch
            checked={autostart}
            label="Start WhispeRRust with Windows"
            onChange={onToggleAutostart}
          />
        </div>

        {autostartError ? (
          <p role="alert" className="mt-2.5 text-[13px] text-bad">
            {friendlyErrorMessage(autostartError)}
          </p>
        ) : null}
      </div>

      <div aria-hidden="true" className="flex items-center justify-center">
        <div className="w-full max-w-[250px] rounded-2xl border border-rim bg-deck/45 p-5">
          <div className="flex items-center justify-between gap-2.5 border-b border-rim/70 pb-3">
            <div className="flex items-center gap-2.5">
              <img src={logoUrl} alt="" className="h-7 w-7 shrink-0" />
              <span className="font-display text-sm font-semibold text-ink">
                WhispeRRust
              </span>
            </div>
            <span
              className="h-2 w-2 rounded-full"
              style={{
                backgroundColor: "#22C55E",
                boxShadow: "0 0 0 3px rgba(34, 197, 94, 0.14)",
              }}
            />
          </div>

          <div className="mt-3 space-y-1.5 text-[13px] text-mist">
            <div className="rounded-lg px-2.5 py-1.5 text-ink">Open window</div>
            <div className="flex items-center justify-between rounded-lg bg-night/70 px-2.5 py-1.5 text-ink">
              <span>Game Mode</span>
              <span className="inline-flex h-4 w-7 items-center rounded-full border border-rim bg-deck p-0.5">
                <span className="h-2.5 w-2.5 rounded-full bg-mist" />
              </span>
            </div>
            <div className="rounded-lg px-2.5 py-1.5">Settings</div>
          </div>

          <p className="mt-3.5 border-t border-rim/70 pt-3 text-xs text-mist">
            Runs in the system tray
          </p>
        </div>
      </div>
    </div>
  );
}
