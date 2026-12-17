import { useRef } from "react";
import { useAudioLevel, WAVEFORM_BAR_BASE } from "../hooks/useAudioLevel";
import { usePrefersReducedMotion } from "../hooks/usePrefersReducedMotion";

export type KeycapVisualState = "off" | "busy" | "ready" | "listening";

interface HoldToTalkButtonProps {
  keyLabel: string;
  visualState: KeycapVisualState;
  isRecording: boolean;
  disabled: boolean;
  onPressStart: () => void;
  onPressEnd: () => void;
}

function keycapFontClass(label: string): string {
  const len = label.length;
  if (len <= 3) return "text-[54px]";
  if (len <= 6) return "text-[36px]";
  return "text-[22px]";
}

export function HoldToTalkButton({
  keyLabel,
  visualState,
  isRecording,
  disabled,
  onPressStart,
  onPressEnd,
}: HoldToTalkButtonProps) {
  const reducedMotion = usePrefersReducedMotion();
  const levels = useAudioLevel(isRecording, reducedMotion);
  const keyboardHeldRef = useRef<boolean>(false);

  const isListening = visualState === "listening";
  const isOff = visualState === "off";
  const isBusy = visualState === "busy";

  const keycapClass = [
    "wk-keycap",
    isListening ? "wk-keycap--listening" : "",
    isOff ? "wk-keycap--off" : "",
    isBusy ? "wk-keycap--busy" : "",
  ]
    .filter(Boolean)
    .join(" ");

  return (
    <div className="relative grid h-[230px] w-full place-items-center">
      <div
        aria-hidden="true"
        className="pointer-events-none absolute inset-0 flex items-center justify-center gap-[7px]"
      >
        {WAVEFORM_BAR_BASE.map((base, idx) => {
          const level = levels[idx] ?? 0;
          const heightPx =
            isListening && !reducedMotion
              ? 8 + base * (20 + level * 105)
              : 6 + base * 22;

          return (
            <span
              key={idx}
              className="w-[5px] rounded-[3px] transition-[height,opacity] duration-75"
              style={{
                height: `${Math.round(heightPx)}px`,
                background: isListening
                  ? "var(--brand-stroke)"
                  : "var(--color-blue)",
                opacity: isListening ? 1 : isOff ? 0.2 : 0.55,
              }}
            />
          );
        })}
      </div>

      <button
        type="button"
        disabled={disabled}
        aria-pressed={isRecording}
        aria-label={
          disabled
            ? `Push-to-talk key ${keyLabel} (model not ready)`
            : isRecording
              ? `Recording active (${keyLabel}), release to stop`
              : `Hold ${keyLabel} to dictate`
        }
        onPointerDown={(event) => {
          if (!disabled && event.button === 0) {
            onPressStart();
          }
        }}
        onPointerUp={onPressEnd}
        onPointerLeave={onPressEnd}
        onPointerCancel={onPressEnd}
        onKeyDown={(event) => {
          if (
            !disabled &&
            !event.repeat &&
            (event.key === " " || event.key === "Enter")
          ) {
            event.preventDefault();
            keyboardHeldRef.current = true;
            onPressStart();
          }
        }}
        onKeyUp={(event) => {
          if (
            keyboardHeldRef.current &&
            (event.key === " " || event.key === "Enter")
          ) {
            event.preventDefault();
            keyboardHeldRef.current = false;
            onPressEnd();
          }
        }}
        onBlur={() => {
          if (keyboardHeldRef.current) {
            keyboardHeldRef.current = false;
            onPressEnd();
          }
        }}
        className={keycapClass}
      >
        <span className={`wk-keycap-label ${keycapFontClass(keyLabel)}`}>
          {keyLabel}
        </span>
      </button>
    </div>
  );
}
