import { useEffect, useRef, useState } from "react";
import type { HistoryEntry } from "../types/engine";

interface HistoryCardProps {
  entries: HistoryEntry[];
  isLoading: boolean;
  isClearing: boolean;
  error: string | null;
  onClear: () => void;
}

function formatEntryTime(timestamp: string): string {
  const parsed = new Date(timestamp);
  if (Number.isNaN(parsed.getTime())) {
    return timestamp;
  }
  return parsed.toLocaleTimeString([], {
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
  });
}

export function HistoryCard({
  entries,
  isLoading,
  isClearing,
  error,
  onClear,
}: HistoryCardProps) {
  const [copiedIndex, setCopiedIndex] = useState<number | null>(null);
  const copyTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  useEffect(() => {
    return () => {
      if (copyTimerRef.current !== null) {
        clearTimeout(copyTimerRef.current);
      }
    };
  }, []);

  const handleCopy = async (text: string, index: number) => {
    try {
      await navigator.clipboard.writeText(text);
      if (copyTimerRef.current !== null) {
        clearTimeout(copyTimerRef.current);
      }
      setCopiedIndex(index);
      copyTimerRef.current = setTimeout(() => {
        copyTimerRef.current = null;
        setCopiedIndex(null);
      }, 1500);
    } catch {
      // Clipboard write may be unavailable outside secure context.
    }
  };

  return (
    <section className="flex flex-[1.3] min-h-[120px] flex-col rounded-xl border border-white/[0.08] bg-[#13161c] p-3.5">
      <div className="mb-2.5 flex items-center justify-between border-b border-white/[0.06] pb-2">
        <h2 className="text-xs font-semibold uppercase tracking-wider text-zinc-400">
          History
        </h2>
        <button
          type="button"
          disabled={entries.length === 0 || isClearing}
          onClick={onClear}
          className="cursor-pointer rounded-md border border-white/[0.08] bg-white/[0.04] px-2 py-0.5 text-[11px] font-medium text-zinc-300 transition-colors hover:bg-white/[0.08] disabled:cursor-not-allowed disabled:opacity-40"
        >
          {isClearing ? "Clearing..." : "Clear"}
        </button>
      </div>

      {error ? (
        <p role="alert" className="mb-2 text-[11px] text-rose-300">
          {error}
        </p>
      ) : null}

      <div className="flex-1 min-h-0 overflow-y-auto pr-1">
        {isLoading ? (
          <div className="flex h-full items-center justify-center text-center">
            <p className="text-xs text-zinc-500">Loading history...</p>
          </div>
        ) : entries.length === 0 ? (
          <div className="flex h-full items-center justify-center text-center">
            <p className="text-xs text-zinc-500">No history yet.</p>
          </div>
        ) : (
          <ul className="flex flex-col gap-2">
            {entries.map((entry, index) => (
              <li
                key={`${entry.timestamp}-${index}`}
                className="flex items-start justify-between gap-2 rounded-lg border border-white/[0.06] bg-white/[0.02] px-2.5 py-2"
              >
                <div className="min-w-0 flex-1">
                  <div className="mb-0.5 font-mono text-[10px] text-zinc-500">
                    {formatEntryTime(entry.timestamp)}
                  </div>
                  <p className="break-words text-xs leading-relaxed text-zinc-200 select-text">
                    {entry.text}
                  </p>
                </div>
                <button
                  type="button"
                  onClick={() => void handleCopy(entry.text, index)}
                  className="shrink-0 cursor-pointer rounded-md border border-white/[0.08] bg-white/[0.04] px-2 py-1 text-[11px] font-medium text-zinc-300 transition-colors hover:bg-white/[0.08]"
                >
                  {copiedIndex === index ? "Copied" : "Copy"}
                </button>
              </li>
            ))}
          </ul>
        )}
      </div>
    </section>
  );
}
