export type StatusTone = "ok" | "cyan" | "blue" | "mist" | "bad";

interface EngineStatusBadgeProps {
  tone: StatusTone;
  label: string;
  subtitle?: string | null;
}

const DOT_STYLES: Record<StatusTone, { bg: string; ring: string }> = {
  ok: { bg: "#22C55E", ring: "0 0 0 4px rgba(34, 197, 94, 0.14)" },
  cyan: { bg: "#00E5FF", ring: "0 0 0 4px rgba(0, 229, 255, 0.16)" },
  blue: { bg: "#1E6FFF", ring: "0 0 0 4px rgba(30, 111, 255, 0.18)" },
  mist: { bg: "#8A96B0", ring: "0 0 0 4px rgba(138, 150, 176, 0.14)" },
  bad: { bg: "#F87171", ring: "0 0 0 4px rgba(248, 113, 113, 0.16)" },
};

export function EngineStatusBadge({
  tone,
  label,
  subtitle,
}: EngineStatusBadgeProps) {
  const dot = DOT_STYLES[tone];

  return (
    <div className="flex min-w-0 items-center gap-2.5 font-semibold text-ink">
      <span
        aria-hidden="true"
        className="h-[9px] w-[9px] shrink-0 rounded-full"
        style={{ backgroundColor: dot.bg, boxShadow: dot.ring }}
      />
      <span className="truncate">{label}</span>
      {subtitle ? (
        <small className="truncate text-[13px] font-normal text-mist tabular-nums">
          {subtitle}
        </small>
      ) : null}
    </div>
  );
}
