import type { EngineState } from "../types/engine";

interface EngineStatusBadgeProps {
  status: EngineState;
  model: string | null;
  gpu: boolean | null;
  percent?: number | null;
}

const STATUS_STYLES: Record<
  EngineState,
  { label: string; pill: string; dot: string }
> = {
  stopped: {
    label: "Stopped",
    pill: "border-zinc-700/80 bg-zinc-800/70 text-zinc-300",
    dot: "bg-zinc-400",
  },
  downloading: {
    label: "Downloading model",
    pill: "border-sky-500/30 bg-sky-500/10 text-sky-300",
    dot: "bg-sky-400 animate-pulse",
  },
  loading: {
    label: "Loading",
    pill: "border-amber-500/30 bg-amber-500/10 text-amber-300",
    dot: "bg-amber-400 animate-pulse",
  },
  ready: {
    label: "Ready",
    pill: "border-emerald-500/30 bg-emerald-500/10 text-emerald-300",
    dot: "bg-emerald-400",
  },
  error: {
    label: "Error",
    pill: "border-rose-500/35 bg-rose-500/10 text-rose-300",
    dot: "bg-rose-400",
  },
};

export function EngineStatusBadge({
  status,
  model,
  gpu,
  percent,
}: EngineStatusBadgeProps) {
  const style = STATUS_STYLES[status];
  const clampedPercent = Math.max(0, Math.min(100, Math.round(percent ?? 0)));
  const label =
    status === "downloading"
      ? `Downloading model\u2026 ${clampedPercent}%`
      : style.label;

  return (
    <div className="flex items-center gap-2">
      {model ? (
        <span className="hidden sm:inline-flex items-center rounded-md border border-white/10 bg-white/[0.03] px-2 py-0.5 font-mono text-[11px] text-zinc-400">
          {model}
          {gpu ? " · CUDA" : ""}
        </span>
      ) : null}
      <span
        data-status={status}
        className={`inline-flex items-center gap-1.5 rounded-full border px-2.5 py-1 text-xs font-medium tracking-wide ${style.pill}`}
      >
        <span className={`h-1.5 w-1.5 rounded-full ${style.dot}`} />
        {label}
      </span>
    </div>
  );
}
