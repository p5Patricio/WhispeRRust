import type { ReactNode } from "react";
import logoUrl from "../assets/logo.svg";
import type { SettingsTab } from "../hooks/useSettings";
import type { EngineState, GpuMemory } from "../types/engine";
import { formatGb, formatModelName } from "../utils/formatters";
import { GameModeToggle } from "./GameModeToggle";

export type AppView = "dictate" | "history" | SettingsTab;

const SETTINGS_VIEWS: ReadonlySet<AppView> = new Set<SettingsTab>([
  "model",
  "audio",
  "hotkeys",
  "overlay",
  "system",
]);

export function isSettingsView(view: AppView): view is SettingsTab {
  return SETTINGS_VIEWS.has(view);
}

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

interface NavItemConfig {
  id: AppView;
  label: string;
  icon: ReactNode;
}

const PRIMARY_ITEMS: NavItemConfig[] = [
  {
    id: "dictate",
    label: "Dictate",
    icon: (
      <svg
        aria-hidden="true"
        viewBox="0 0 24 24"
        fill="none"
        stroke="currentColor"
        strokeWidth="1.8"
        strokeLinecap="round"
        strokeLinejoin="round"
        className="h-[18px] w-[18px] shrink-0"
      >
        <rect x="5" y="4" width="14" height="16" rx="3" />
        <path d="M9 10v4M12 8v8M15 10v4" />
      </svg>
    ),
  },
  {
    id: "history",
    label: "History",
    icon: (
      <svg
        aria-hidden="true"
        viewBox="0 0 24 24"
        fill="none"
        stroke="currentColor"
        strokeWidth="1.8"
        strokeLinecap="round"
        strokeLinejoin="round"
        className="h-[18px] w-[18px] shrink-0"
      >
        <path d="M4 12a8 8 0 1 0 2.3-5.7M4 4v3h3M12 8v4l3 2" />
      </svg>
    ),
  },
];

const SETTINGS_ITEMS: NavItemConfig[] = [
  {
    id: "model",
    label: "Model",
    icon: (
      <svg
        aria-hidden="true"
        viewBox="0 0 24 24"
        fill="none"
        stroke="currentColor"
        strokeWidth="1.8"
        strokeLinecap="round"
        strokeLinejoin="round"
        className="h-[18px] w-[18px] shrink-0"
      >
        <rect x="6" y="6" width="12" height="12" rx="2" />
        <rect x="9.5" y="9.5" width="5" height="5" rx="0.8" />
        <path d="M9 3v3M15 3v3M9 18v3M15 18v3M3 9h3M3 15h3M18 9h3M18 15h3" />
      </svg>
    ),
  },
  {
    id: "audio",
    label: "Audio",
    icon: (
      <svg
        aria-hidden="true"
        viewBox="0 0 24 24"
        fill="none"
        stroke="currentColor"
        strokeWidth="1.8"
        strokeLinecap="round"
        strokeLinejoin="round"
        className="h-[18px] w-[18px] shrink-0"
      >
        <rect x="9" y="3" width="6" height="10" rx="3" />
        <path d="M6 10a6 6 0 0 0 12 0M12 16v5M9 21h6" />
      </svg>
    ),
  },
  {
    id: "hotkeys",
    label: "Hotkeys",
    icon: (
      <svg
        aria-hidden="true"
        viewBox="0 0 24 24"
        fill="none"
        stroke="currentColor"
        strokeWidth="1.8"
        strokeLinecap="round"
        strokeLinejoin="round"
        className="h-[18px] w-[18px] shrink-0"
      >
        <rect x="3" y="6" width="18" height="12" rx="2.5" />
        <path d="M7 10h.01M10.5 10h.01M14 10h.01M17 10h.01M8 14h8" />
      </svg>
    ),
  },
  {
    id: "overlay",
    label: "Overlay",
    icon: (
      <svg
        aria-hidden="true"
        viewBox="0 0 24 24"
        fill="none"
        stroke="currentColor"
        strokeWidth="1.8"
        strokeLinecap="round"
        strokeLinejoin="round"
        className="h-[18px] w-[18px] shrink-0"
      >
        <rect x="3" y="4" width="18" height="16" rx="2.5" />
        <rect x="11" y="13" width="7" height="4" rx="2" />
      </svg>
    ),
  },
  {
    id: "system",
    label: "System",
    icon: (
      <svg
        aria-hidden="true"
        viewBox="0 0 24 24"
        fill="none"
        stroke="currentColor"
        strokeWidth="1.8"
        strokeLinecap="round"
        strokeLinejoin="round"
        className="h-[18px] w-[18px] shrink-0"
      >
        <circle cx="12" cy="12" r="3" />
        <path d="M19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z" />
      </svg>
    ),
  },
];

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

  const renderNavItem = (item: NavItemConfig) => {
    const active = activeView === item.id;
    return (
      <button
        key={item.id}
        type="button"
        onClick={() => onSelectView(item.id)}
        aria-current={active ? "page" : undefined}
        className={`flex w-full cursor-pointer items-center gap-2.5 rounded-lg px-2.5 py-[7px] text-left text-sm font-medium transition-colors ${
          active
            ? "bg-deck text-ink shadow-[inset_2px_0_0_var(--color-cyan)]"
            : "text-mist hover:bg-deck/60 hover:text-ink"
        }`}
      >
        {item.icon}
        {item.label}
      </button>
    );
  };

  return (
    <aside className="flex h-full min-h-0 flex-col gap-2 border-r border-rim px-3.5 py-5">
      <div className="flex shrink-0 items-center gap-2.5 px-2 pb-3.5">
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

      <nav
        aria-label="Primary"
        className="-mx-1 flex min-h-0 flex-1 flex-col gap-0.5 overflow-y-auto px-1 py-1"
      >
        {PRIMARY_ITEMS.map(renderNavItem)}

        <div
          role="group"
          aria-labelledby="sidebar-settings-heading"
          className="mt-2.5 flex flex-col gap-0.5 border-t border-rim/60 pt-2.5"
        >
          <span
            id="sidebar-settings-heading"
            className="px-2.5 pb-1 text-xs font-medium text-mist/75"
          >
            Settings
          </span>
          {SETTINGS_ITEMS.map(renderNavItem)}
        </div>
      </nav>

      <section
        aria-label="Engine summary"
        className="mt-auto grid shrink-0 gap-2.5 rounded-[10px] border border-rim p-3"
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
