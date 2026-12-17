import { useEffect, useMemo, useRef, useState } from "react";
import type { HistoryEntry } from "../types/engine";
import { groupHistoryByDay } from "../utils/formatters";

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
  });
}

export function HistoryCard({
  entries,
  isLoading,
  isClearing,
  error,
  onClear,
}: HistoryCardProps) {
  const [query, setQuery] = useState<string>("");
  const [confirmClear, setConfirmClear] = useState<boolean>(false);
  const [copiedKey, setCopiedKey] = useState<string | null>(null);
  const copyTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  useEffect(() => {
    return () => {
      if (copyTimerRef.current !== null) {
        clearTimeout(copyTimerRef.current);
      }
    };
  }, []);

  useEffect(() => {
    if (entries.length === 0) {
      setConfirmClear(false);
    }
  }, [entries.length]);

  const filteredEntries = useMemo(() => {
    const trimmed = query.trim().toLowerCase();
    if (!trimmed) {
      return entries;
    }
    return entries.filter((entry) =>
      entry.text.toLowerCase().includes(trimmed),
    );
  }, [entries, query]);

  const dayGroups = useMemo(
    () => groupHistoryByDay(filteredEntries),
    [filteredEntries],
  );

  const handleCopy = async (text: string, key: string) => {
    try {
      await navigator.clipboard.writeText(text);
      if (copyTimerRef.current !== null) {
        clearTimeout(copyTimerRef.current);
      }
      setCopiedKey(key);
      copyTimerRef.current = setTimeout(() => {
        copyTimerRef.current = null;
        setCopiedKey(null);
      }, 1500);
    } catch {
      // Clipboard write may be unavailable outside secure context.
    }
  };

  const countLabel =
    entries.length === 1 ? "1 dictation" : `${entries.length} dictations`;

  return (
    <div className="grid h-full min-h-0 grid-rows-[auto_1fr]">
      <header className="flex items-center justify-between gap-4 border-b border-rim px-7 py-[18px]">
        <div className="flex items-baseline gap-3">
          <h1 className="font-display text-[17px] font-semibold tracking-[-0.01em] text-ink">
            History
          </h1>
          <span className="text-[13px] text-mist">{countLabel}</span>
        </div>

        <div className="flex items-center gap-2">
          {confirmClear ? (
            <>
              <span className="text-[13px] text-mist">Clear all history?</span>
              <button
                type="button"
                disabled={isClearing}
                onClick={() => setConfirmClear(false)}
                className="wk-btn-ghost"
              >
                Cancel
              </button>
              <button
                type="button"
                disabled={isClearing}
                onClick={() => {
                  setConfirmClear(false);
                  onClear();
                }}
                className="cursor-pointer rounded-[9px] border border-bad/45 bg-bad/15 px-3.5 py-2 text-sm font-medium leading-none text-bad transition-colors hover:bg-bad/25 disabled:cursor-not-allowed disabled:opacity-50"
              >
                {isClearing ? "Clearing…" : "Confirm clear"}
              </button>
            </>
          ) : (
            <button
              type="button"
              disabled={entries.length === 0 || isClearing}
              onClick={() => setConfirmClear(true)}
              className="wk-btn-ghost"
            >
              Clear history
            </button>
          )}
        </div>
      </header>

      <div className="flex min-h-0 flex-col gap-4 px-7 py-5">
        <div className="relative">
          <svg
            aria-hidden="true"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            strokeWidth="1.8"
            strokeLinecap="round"
            className="pointer-events-none absolute top-1/2 left-3.5 h-4 w-4 -translate-y-1/2 text-mist"
          >
            <circle cx="11" cy="11" r="7" />
            <path d="m20 20-3.5-3.5" />
          </svg>
          <input
            type="search"
            aria-label="Search history"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Search dictations…"
            className="w-full rounded-[10px] border border-rim bg-deck py-2 pr-20 pl-10 text-sm text-ink placeholder:text-mist"
          />
          {query ? (
            <button
              type="button"
              onClick={() => setQuery("")}
              className="absolute top-1/2 right-2 -translate-y-1/2 cursor-pointer rounded-md px-2 py-1 text-xs font-medium text-mist hover:bg-night hover:text-ink"
            >
              Clear
            </button>
          ) : null}
        </div>

        {error ? (
          <div
            role="alert"
            className="rounded-xl border border-bad/40 bg-bad/10 px-4 py-2.5 text-sm text-ink"
          >
            {error}
          </div>
        ) : null}

        <div className="min-h-0 flex-1 overflow-y-auto pr-1">
          {isLoading ? (
            <div className="flex h-full items-center justify-center text-center">
              <p className="text-sm text-mist">Loading history…</p>
            </div>
          ) : entries.length === 0 ? (
            <div className="flex h-full flex-col items-center justify-center gap-1.5 text-center">
              <p className="font-display text-base font-semibold text-ink">
                No dictations yet
              </p>
              <p className="max-w-[40ch] text-sm text-mist">
                Completed dictations are saved locally and appear here grouped by day.
              </p>
            </div>
          ) : filteredEntries.length === 0 ? (
            <div className="flex h-full flex-col items-center justify-center gap-2 text-center">
              <p className="font-display text-base font-semibold text-ink">
                No matching dictations
              </p>
              <p className="text-sm text-mist">
                Try a different search term or clear the filter.
              </p>
            </div>
          ) : (
            <div className="flex flex-col gap-6 pb-2">
              {dayGroups.map((group) => (
                <section key={group.key} aria-label={group.label}>
                  <h2 className="mb-2.5 text-[13px] font-medium text-mist">
                    {group.label}
                  </h2>
                  <ul className="flex flex-col gap-2">
                    {group.entries.map((entry, idx) => {
                      const rowKey = `${group.key}-${entry.timestamp}-${idx}`;
                      return (
                        <li
                          key={rowKey}
                          className="flex items-start justify-between gap-4 rounded-xl border border-rim bg-deck/55 px-4 py-3"
                        >
                          <div className="min-w-0 flex-1">
                            <div className="mb-1 text-[12.5px] text-mist tabular-nums">
                              {formatEntryTime(entry.timestamp)}
                            </div>
                            <p className="break-words text-sm leading-relaxed text-ink select-text">
                              {entry.text}
                            </p>
                          </div>
                          <button
                            type="button"
                            onClick={() => void handleCopy(entry.text, rowKey)}
                            className="wk-btn-ghost shrink-0 self-center"
                          >
                            {copiedKey === rowKey ? "Copied" : "Copy"}
                          </button>
                        </li>
                      );
                    })}
                  </ul>
                </section>
              ))}
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
