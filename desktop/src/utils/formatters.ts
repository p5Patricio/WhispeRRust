import type { HistoryEntry } from "../types/engine";

/**
 * Strips `ggml-` prefix and `.bin` suffix from resolved model filenames for display.
 */
export function formatModelName(raw: string | null | undefined): string {
  const trimmed = raw?.trim();
  if (!trimmed) {
    return "small";
  }
  return trimmed.replace(/^ggml-/, "").replace(/\.bin$/i, "");
}

/**
 * Formats gigabytes for the sidebar VRAM readout (e.g. `1.8`, `8`, `0`).
 */
export function formatGb(gb: number): string {
  if (!Number.isFinite(gb) || gb < 0.05) {
    return "0";
  }
  const rounded = Math.round(gb);
  if (Math.abs(gb - rounded) < 0.05) {
    return String(rounded);
  }
  return gb.toFixed(1);
}

/**
 * Formats recording elapsed seconds as `m:ss` (e.g. `0:04`).
 */
export function formatElapsed(totalSeconds: number): string {
  const safe = Math.max(0, Math.floor(totalSeconds));
  const mins = Math.floor(safe / 60);
  const secs = safe % 60;
  return `${mins}:${secs.toString().padStart(2, "0")}`;
}

/**
 * Counts whitespace-separated words in a transcript string.
 */
export function countWords(text: string): number {
  const trimmed = text.trim();
  if (!trimmed) {
    return 0;
  }
  return trimmed.split(/\s+/).length;
}

/**
 * Formats a timestamp in milliseconds into plain relative copy.
 */
export function formatRelativeTime(timestampMs: number, nowMs: number = Date.now()): string {
  if (!Number.isFinite(timestampMs)) {
    return "just now";
  }
  const diffSec = Math.max(0, Math.floor((nowMs - timestampMs) / 1000));
  if (diffSec < 45) {
    return "just now";
  }
  const mins = Math.floor(diffSec / 60);
  if (mins < 60) {
    return mins === 1 ? "1 minute ago" : `${mins} minutes ago`;
  }
  const hours = Math.floor(mins / 60);
  if (hours < 24) {
    return hours === 1 ? "1 hour ago" : `${hours} hours ago`;
  }
  const targetDay = new Date(timestampMs);
  const today = new Date(nowMs);
  const yesterday = new Date(today.getFullYear(), today.getMonth(), today.getDate() - 1);
  if (
    targetDay.getFullYear() === yesterday.getFullYear() &&
    targetDay.getMonth() === yesterday.getMonth() &&
    targetDay.getDate() === yesterday.getDate()
  ) {
    return "yesterday";
  }
  return targetDay.toLocaleDateString(undefined, {
    month: "short",
    day: "numeric",
  });
}

/**
 * Converts backend error strings into clear, actionable user-facing copy without raw traces.
 */
export function friendlyErrorMessage(raw: string): string {
  const firstLine =
    raw
      .split(/\r?\n/)
      .map((line) => line.trim())
      .find((line) => line.length > 0) ?? "Something went wrong.";

  const cleaned = firstLine
    .replace(/^(error|fatal|panic):\s*/i, "")
    .replace(/\[[^\]]+\]\s*/g, "")
    .trim();
  const lower = cleaned.toLowerCase();

  if (lower.includes("inference binary not found")) {
    return "The speech engine binary is missing. Reinstall the app or check your installation folder.";
  }
  if (lower.includes("failed to download model")) {
    return "Could not download the speech model. Check your internet connection and select Load model to try again.";
  }
  if (lower.includes("no input device") || lower.includes("device not found")) {
    return "Microphone unavailable. Check that a microphone is connected and selected in Settings.";
  }
  if (lower.includes("cannot start recording") || lower.includes("not ready")) {
    return "The speech model is not loaded yet. Select Load model before dictating.";
  }
  if (lower.includes("shortcut") || lower.includes("hotkey")) {
    return `${cleaned.replace(/[.!]+$/, "")}. Choose a different key in Settings.`;
  }

  const withoutBang = cleaned.replace(/!+/g, ".");
  if (!withoutBang) {
    return "Something went wrong. Select Load model to try again.";
  }
  return withoutBang.endsWith(".") ? withoutBang : `${withoutBang}.`;
}

export interface HistoryDayGroup {
  key: string;
  label: string;
  entries: HistoryEntry[];
}

function dayKey(date: Date): string {
  const y = date.getFullYear();
  const m = String(date.getMonth() + 1).padStart(2, "0");
  const d = String(date.getDate()).padStart(2, "0");
  return `${y}-${m}-${d}`;
}

function formatDayHeading(date: Date, now: Date): string {
  if (dayKey(date) === dayKey(now)) {
    return "Today";
  }
  const yesterday = new Date(now.getFullYear(), now.getMonth(), now.getDate() - 1);
  if (dayKey(date) === dayKey(yesterday)) {
    return "Yesterday";
  }
  const options: Intl.DateTimeFormatOptions = {
    weekday: "long",
    month: "short",
    day: "numeric",
  };
  if (date.getFullYear() !== now.getFullYear()) {
    options.year = "numeric";
  }
  return date.toLocaleDateString(undefined, options);
}

/**
 * Groups history entries by local calendar day while preserving entry order.
 */
export function groupHistoryByDay(
  entries: HistoryEntry[],
  now: Date = new Date(),
): HistoryDayGroup[] {
  const groups: HistoryDayGroup[] = [];
  const indexByKey = new Map<string, number>();

  for (const entry of entries) {
    const parsed = new Date(entry.timestamp);
    const valid = !Number.isNaN(parsed.getTime());
    const key = valid ? dayKey(parsed) : "unknown";
    const label = valid ? formatDayHeading(parsed, now) : "Earlier";

    const existingIdx = indexByKey.get(key);
    if (existingIdx !== undefined) {
      groups[existingIdx].entries.push(entry);
    } else {
      indexByKey.set(key, groups.length);
      groups.push({ key, label, entries: [entry] });
    }
  }

  return groups;
}
