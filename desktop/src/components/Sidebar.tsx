import logoUrl from "../assets/logo.svg";
import type { EngineState, GpuMemory } from "../types/engine";
import { formatGb, formatModelName } from "../utils/formatters";
import { GameModeToggle } from "./GameModeToggle";

export type AppView = "dictate" | "history" | "settings";

interface SidebarProps {
  activeView: AppView;
  onSelectView: (view: AppView) => void;
  status: EngineState;
  model: string | null;
  configuredModel: string;
  gpu: boolean | null;
  gpuMemory: GpuMemory | null;
  gameMode: boolean;
  isPending: boolean;
  onToggleGameMode: (nextEnabled: boolean) => void;
}

function getModelSummary(
  status: EngineState,
  model: string | null,
  configuredModel: string,
  gpu: boolean | null,
): string {
  const name = formatModelName(model ?? configuredModel);
  if (status === "ready") {
    return `${name} · ${gpu === false ? "CPU" : "GPU"}`;
  }
  if (status === "downloading") {
    return `${name} · downloading`;
  }
  if (status === "loading") {
    return `${name} · loading`;
  }
  return `${name} · not loaded`;
}

export function Sidebar({
  activeView,
  onSelectView,
  status,
  model,
  configuredModel,
  gpu,
  gpuMemory,
  gameMode,
  isPending,
  onToggleGameMode,
}: SidebarProps) {
  const modelSummary = getModelSummary(status, model, configuredModel, gpu);
  const vramPercent =
    gpuMemory && gpuMemory.total_gb > 0
      ? Math.max(0, Math.min(100, (gpuMemory.used_gb / gpuMemory.total_gb) * 100))
      : 0;

  return (
    <aside className="flex h-full min-h-0 flex-col gap-1 border-r border-rim px-3.5 py-5">
      <div className="flex items-center gap-2.5 px-2 pb-[22px]">
        <img
          src={logoUrl}
          alt=""
          aria-hidden="true"
          className="h-[38px] w-[38px] shrink-0"
        />
        <span className="font-display text-[17px] font-semibold leading-none tracking-[-0.01em] text-ink">
          WhispeRRust
        </span>
      </div>

      <nav aria-label="Primary" className="flex flex-col gap-1">
        <button
          type="button"
          onClick={() => onSelectView("dictate")}
          aria-current={activeView === "dictate" ? "page" : undefined}
          className={`flex w-full cursor-pointer items-center gap-2.5 rounded-lg px-2.5 py-[9px] text-left text-sm font-medium transition-colors ${
            activeView === "dictate"
              ? "bg-deck text-ink shadow-[inset_2px_0_0_var(--color-cyan)]"
              : "text-mist hover:bg-deck/60 hover:text-ink"
          }`}
        >
          <svg
            aria-hidden="true"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            strokeWidth="1.8"
            strokeLinecap="round"
            className="h-[18px] w-[18px] shrink-0"
          >
            <rect x="5" y="4" width="14" height="16" rx="3" />
            <path d="M9 10v4M12 8v8M15 10v4" />
          </svg>
          Dictate
        </button>

        <button
          type="button"
          onClick={() => onSelectView("history")}
          aria-current={activeView === "history" ? "page" : undefined}
          className={`flex w-full cursor-pointer items-center gap-2.5 rounded-lg px-2.5 py-[9px] text-left text-sm font-medium transition-colors ${
            activeView === "history"
              ? "bg-deck text-ink shadow-[inset_2px_0_0_var(--color-cyan)]"
              : "text-mist hover:bg-deck/60 hover:text-ink"
          }`}
        >
          <svg
            aria-hidden="true"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            strokeWidth="1.8"
            strokeLinecap="round"
            className="h-[18px] w-[18px] shrink-0"
          >
            <path d="M4 12a8 8 0 1 0 2.3-5.7M4 4v3h3M12 8v4l3 2" />
          </svg>
          History
        </button>

        <button
          type="button"
          onClick={() => onSelectView("settings")}
          aria-current={activeView === "settings" ? "page" : undefined}
          className={`flex w-full cursor-pointer items-center gap-2.5 rounded-lg px-2.5 py-[9px] text-left text-sm font-medium transition-colors ${
            activeView === "settings"
              ? "bg-deck text-ink shadow-[inset_2px_0_0_var(--color-cyan)]"
              : "text-mist hover:bg-deck/60 hover:text-ink"
          }`}
        >
          <svg
            aria-hidden="true"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            strokeWidth="1.8"
            strokeLinecap="round"
            className="h-[18px] w-[18px] shrink-0"
          >
            <circle cx="12" cy="12" r="3" />
            <path d="M19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z" />
          </svg>
          Settings
        </button>
      </nav>

      <section
        aria-label="Engine summary"
        className="mt-auto grid gap-2.5 rounded-[10px] border border-rim p-3"
      >
        <div className="flex items-center justify-between gap-2 text-[13px]">
          <span className="text-mist">Model</span>
          <span className="truncate font-medium text-ink" title={modelSummary}>
            {modelSummary}
          </span>
        </div>

        {gpuMemory !== null ? (
          <>
            <div className="flex items-center justify-between gap-2 text-[13px]">
              <span className="text-mist">VRAM in use</span>
              <span className="tabular-nums text-ink">
                {formatGb(gpuMemory.used_gb)} of {formatGb(gpuMemory.total_gb)} GB
              </span>
            </div>
            <div
              role="progressbar"
              aria-label="GPU VRAM usage"
              aria-valuemin={0}
              aria-valuemax={100}
              aria-valuenow={Math.round(vramPercent)}
              className="h-1.5 overflow-hidden rounded-full bg-deck"
            >
              <div
                className="h-full rounded-full transition-[width] duration-200 ease-out"
                style={{
                  width: `${vramPercent}%`,
                  background: "var(--brand-stroke-h)",
                }}
              />
            </div>
          </>
        ) : null}

        <GameModeToggle
          enabled={gameMode}
          pending={isPending}
          onToggle={onToggleGameMode}
        />
      </section>
    </aside>
  );
}
