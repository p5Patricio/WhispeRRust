import type { RefObject } from "react";
import logoUrl from "../../assets/logo.svg";
import type {
  EngineState,
  ModelDownloadEventPayload,
} from "../../types/engine";
import { formatModelName, friendlyErrorMessage } from "../../utils/formatters";

export interface WelcomeStepProps {
  status: EngineState;
  model: string | null;
  configuredModel: string;
  gpu: boolean | null;
  error: string | null;
  downloadProgress: ModelDownloadEventPayload | null;
  isPending: boolean;
  hasResolvedStatus: boolean;
  onRetryLoad: () => void;
  headingRef: RefObject<HTMLHeadingElement | null>;
}

export function WelcomeStep({
  status,
  model,
  configuredModel,
  gpu,
  error,
  downloadProgress,
  isPending,
  hasResolvedStatus,
  onRetryLoad,
  headingRef,
}: WelcomeStepProps) {
  const cleanModel = formatModelName(model ?? configuredModel);
  const downloadPercent = Math.max(
    0,
    Math.min(100, Math.round(downloadProgress?.percent ?? 0)),
  );
  const downloadModel = formatModelName(downloadProgress?.model ?? cleanModel);

  return (
    <div className="grid w-full grid-cols-[minmax(0,52ch)_1fr] items-center gap-10">
      <div className="max-w-[52ch]">
        <h1
          ref={headingRef}
          tabIndex={-1}
          className="font-display text-[26px] font-semibold leading-[1.2] tracking-[-0.015em] text-ink outline-none"
        >
          Welcome to WhispeRRust
        </h1>
        <p className="mt-3 text-[15px] leading-relaxed text-mist">
          Speak, and your words land right where your cursor is. Everything
          stays on this PC.
        </p>

        <div className="mt-6">
          {status === "error" ? (
            <div
              role="alert"
              className="flex flex-col gap-3 rounded-xl border border-bad/40 bg-bad/10 p-4"
            >
              <div className="flex items-start gap-2.5">
                <span
                  aria-hidden="true"
                  className="mt-1.5 h-[9px] w-[9px] shrink-0 rounded-full"
                  style={{
                    backgroundColor: "#F87171",
                    boxShadow: "0 0 0 4px rgba(248, 113, 113, 0.16)",
                  }}
                />
                <div className="min-w-0">
                  <p className="font-semibold text-ink">
                    Could not start the speech engine
                  </p>
                  <p className="mt-1 text-[13px] leading-snug text-mist">
                    {friendlyErrorMessage(
                      error ?? "Could not start the speech engine.",
                    )}
                  </p>
                </div>
              </div>
              <button
                type="button"
                disabled={isPending}
                onClick={onRetryLoad}
                className="wk-btn-ghost self-start"
              >
                {isPending ? "Trying again…" : "Try again"}
              </button>
            </div>
          ) : (
            <div
              aria-live="polite"
              className="rounded-xl border border-rim bg-deck/45 p-4"
            >
              {status === "ready" ? (
                <div className="flex items-start gap-2.5">
                  <span
                    aria-hidden="true"
                    className="mt-1.5 h-[9px] w-[9px] shrink-0 rounded-full"
                    style={{
                      backgroundColor: "#22C55E",
                      boxShadow: "0 0 0 4px rgba(34, 197, 94, 0.14)",
                    }}
                  />
                  <div>
                    <p className="font-semibold text-ink">Ready</p>
                    <p className="mt-0.5 text-[13px] text-mist">
                      {gpu === false
                        ? "Running on your processor (CPU)"
                        : "Running on your NVIDIA GPU"}
                    </p>
                  </div>
                </div>
              ) : status === "downloading" ? (
                <div className="flex flex-col gap-2.5">
                  <div className="flex items-center justify-between gap-3">
                    <div className="flex items-center gap-2.5">
                      <span
                        aria-hidden="true"
                        className="h-[9px] w-[9px] shrink-0 rounded-full"
                        style={{
                          backgroundColor: "#1E6FFF",
                          boxShadow: "0 0 0 4px rgba(30, 111, 255, 0.18)",
                        }}
                      />
                      <p className="font-semibold text-ink">
                        Preparing {downloadModel}
                      </p>
                    </div>
                    <span className="text-[13px] text-mist tabular-nums">
                      {downloadPercent}%
                    </span>
                  </div>
                  <div
                    role="progressbar"
                    aria-label={`Preparing ${downloadModel}`}
                    aria-valuemin={0}
                    aria-valuemax={100}
                    aria-valuenow={downloadPercent}
                    className="h-1.5 w-full overflow-hidden rounded-full bg-night"
                  >
                    <div
                      className="h-full rounded-full transition-[width] duration-150 ease-out"
                      style={{
                        width: `${downloadPercent}%`,
                        background: "var(--brand-stroke-h)",
                      }}
                    />
                  </div>
                </div>
              ) : (
                <div className="flex items-start gap-2.5">
                  <span
                    aria-hidden="true"
                    className="mt-1.5 h-[9px] w-[9px] shrink-0 rounded-full"
                    style={{
                      backgroundColor: "#1E6FFF",
                      boxShadow: "0 0 0 4px rgba(30, 111, 255, 0.18)",
                    }}
                  />
                  <div>
                    <p className="font-semibold text-ink">
                      Preparing speech engine
                    </p>
                    <p className="mt-0.5 text-[13px] text-mist">
                      {hasResolvedStatus
                        ? `Loading ${cleanModel} into memory`
                        : "Checking speech engine…"}
                    </p>
                  </div>
                </div>
              )}
            </div>
          )}
        </div>
      </div>

      <div className="flex items-center justify-center">
        <div className="flex h-[220px] w-[220px] items-center justify-center rounded-2xl border border-rim bg-deck/45">
          <img
            src={logoUrl}
            alt=""
            aria-hidden="true"
            className="h-40 w-40"
          />
        </div>
      </div>
    </div>
  );
}
