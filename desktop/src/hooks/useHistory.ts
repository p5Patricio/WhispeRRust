import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { HistoryEntry } from "../types/engine";

const DEFAULT_HISTORY_LIMIT = 100;

function formatError(err: unknown): string {
  if (err instanceof Error) return err.message;
  if (typeof err === "string") return err;
  return "Unexpected history error";
}

export interface UseHistoryResult {
  entries: HistoryEntry[];
  isLoading: boolean;
  isClearing: boolean;
  historyError: string | null;
  clearHistory: () => Promise<void>;
}

/**
 * Container hook loading persisted dictation history from `get_history`,
 * refreshing on `history-updated`, and clearing via `clear_history`.
 */
export function useHistory(): UseHistoryResult {
  const [entries, setEntries] = useState<HistoryEntry[]>([]);
  const [isLoading, setIsLoading] = useState<boolean>(true);
  const [isClearing, setIsClearing] = useState<boolean>(false);
  const [historyError, setHistoryError] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    let unlistenHistory: UnlistenFn | undefined;

    async function fetchHistory() {
      try {
        const rows = await invoke<HistoryEntry[]>("get_history", {
          limit: DEFAULT_HISTORY_LIMIT,
        });
        if (!cancelled && Array.isArray(rows)) {
          setEntries(rows);
          setHistoryError(null);
        }
      } catch {
        // Ignore when running outside Tauri runtime (e.g., standalone Vite preview).
      } finally {
        if (!cancelled) {
          setIsLoading(false);
        }
      }
    }

    async function init() {
      await fetchHistory();
      try {
        const unlisten = await listen("history-updated", () => {
          void fetchHistory();
        });
        if (cancelled) {
          unlisten();
        } else {
          unlistenHistory = unlisten;
        }
      } catch {
        // Ignore event registration failure outside Tauri runtime.
      }
    }

    void init();

    return () => {
      cancelled = true;
      unlistenHistory?.();
    };
  }, []);

  const clearHistory = useCallback(async () => {
    setIsClearing(true);
    setHistoryError(null);
    try {
      await invoke("clear_history");
      setEntries([]);
    } catch (err) {
      setHistoryError(formatError(err));
    } finally {
      setIsClearing(false);
    }
  }, []);

  return {
    entries,
    isLoading,
    isClearing,
    historyError,
    clearHistory,
  };
}
