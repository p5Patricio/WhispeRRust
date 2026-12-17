import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { HotkeysConfig, WhispeRRustConfig } from "../types/engine";

export const DEFAULT_HOTKEYS: HotkeysConfig = {
  ptt: "f9",
  toggle: "f10",
  load_model_key: "",
  cancel: "esc",
};

export interface AppConfigSummary {
  hotkeys: HotkeysConfig;
  configuredModel: string;
}

/**
 * Loads hotkey and model metadata from `get_config` and refreshes on `config-updated`.
 */
export function useAppConfig(): AppConfigSummary {
  const [hotkeys, setHotkeys] = useState<HotkeysConfig>(DEFAULT_HOTKEYS);
  const [configuredModel, setConfiguredModel] = useState<string>("small");

  useEffect(() => {
    let cancelled = false;
    let unlisten: UnlistenFn | undefined;

    async function load() {
      try {
        const cfg = await invoke<WhispeRRustConfig>("get_config");
        if (!cancelled && cfg) {
          if (cfg.hotkeys) {
            setHotkeys(cfg.hotkeys);
          }
          if (cfg.model?.name) {
            setConfiguredModel(cfg.model.name === "auto" ? "small" : cfg.model.name);
          }
        }
      } catch {
        // Ignore outside Tauri runtime and keep defaults.
      }
    }

    async function init() {
      await load();
      try {
        const fn = await listen("config-updated", () => {
          void load();
        });
        if (cancelled) {
          fn();
        } else {
          unlisten = fn;
        }
      } catch {
        // Ignore outside Tauri runtime.
      }
    }

    void init();

    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, []);

  return { hotkeys, configuredModel };
}
