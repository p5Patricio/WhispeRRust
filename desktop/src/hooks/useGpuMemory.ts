import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { GpuMemory } from "../types/engine";

const POLL_INTERVAL_MS = 5000;

/**
 * Polls `get_gpu_memory()` every 5 s while `enabled` is true (and document is visible).
 * Returns `null` when `nvidia-smi` is unavailable or polling is disabled.
 */
export function useGpuMemory(enabled: boolean, refreshKey?: unknown): GpuMemory | null {
  const [gpuMemory, setGpuMemory] = useState<GpuMemory | null>(null);

  useEffect(() => {
    if (!enabled) {
      return;
    }

    let cancelled = false;
    let inFlight = false;

    async function poll() {
      if (cancelled || inFlight || document.hidden) {
        return;
      }
      inFlight = true;
      try {
        const result = await invoke<GpuMemory | null>("get_gpu_memory");
        if (!cancelled) {
          setGpuMemory(result ?? null);
        }
      } catch {
        if (!cancelled) {
          setGpuMemory(null);
        }
      } finally {
        inFlight = false;
      }
    }

    void poll();
    const intervalId = setInterval(() => {
      void poll();
    }, POLL_INTERVAL_MS);

    const onVisibilityChange = () => {
      if (!document.hidden) {
        void poll();
      }
    };
    document.addEventListener("visibilitychange", onVisibilityChange);

    return () => {
      cancelled = true;
      clearInterval(intervalId);
      document.removeEventListener("visibilitychange", onVisibilityChange);
    };
  }, [enabled, refreshKey]);

  return gpuMemory;
}
