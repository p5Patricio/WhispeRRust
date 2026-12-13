import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { HotkeysConfig, WhispeRRustConfig } from "../types/engine";

const DEFAULT_HOTKEYS: HotkeysConfig = {
  ptt: "f9",
  toggle: "f10",
  load_model_key: "",
  cancel: "esc",
};

const TOKEN_LABELS: Record<string, string> = {
  ctrl: "Ctrl",
  control: "Ctrl",
  shift: "Shift",
  alt: "Alt",
  win: "Win",
  cmd: "Cmd",
  super: "Super",
  meta: "Meta",
  esc: "Esc",
  escape: "Esc",
  space: "Space",
  enter: "Enter",
  return: "Enter",
  tab: "Tab",
  insert: "Insert",
  ins: "Insert",
  delete: "Delete",
  del: "Delete",
  home: "Home",
  end: "End",
  page_up: "Page Up",
  pageup: "Page Up",
  page_down: "Page Down",
  pagedown: "Page Down",
  pause: "Pause",
  scroll_lock: "Scroll Lock",
  scrolllock: "Scroll Lock",
  caps_lock: "Caps Lock",
  capslock: "Caps Lock",
  backspace: "Backspace",
};

function formatKeyToken(token: string): string {
  const lower = token.trim().toLowerCase();
  if (lower in TOKEN_LABELS) {
    return TOKEN_LABELS[lower];
  }
  if (/^f\d{1,2}$/.test(lower) || lower.length === 1) {
    return lower.toUpperCase();
  }
  return token.trim();
}

function formatHotkey(value: string | string[]): string {
  const tokens = Array.isArray(value) ? value : value.split("+");
  return tokens
    .map(formatKeyToken)
    .filter((part) => part.length > 0)
    .join("+");
}

function buildHintParts(hotkeys: HotkeysConfig): string[] {
  const parts: string[] = [];
  const ptt = formatHotkey(hotkeys.ptt);
  if (ptt) {
    parts.push(`${ptt} hold to talk`);
  }
  const toggle = formatHotkey(hotkeys.toggle);
  if (toggle) {
    parts.push(`${toggle} toggle`);
  }
  if (hotkeys.cancel.trim()) {
    const cancel = formatHotkey(hotkeys.cancel);
    if (cancel) {
      parts.push(`${cancel} cancel`);
    }
  }
  if (hotkeys.load_model_key.trim()) {
    const loadModel = formatHotkey(hotkeys.load_model_key);
    if (loadModel) {
      parts.push(`${loadModel} game mode`);
    }
  }
  return parts;
}

export function HotkeyHint() {
  const [hotkeys, setHotkeys] = useState<HotkeysConfig>(DEFAULT_HOTKEYS);

  useEffect(() => {
    let cancelled = false;

    async function load() {
      try {
        const cfg = await invoke<WhispeRRustConfig>("get_config");
        if (!cancelled && cfg?.hotkeys) {
          setHotkeys(cfg.hotkeys);
        }
      } catch {
        // Ignore outside Tauri runtime and keep default hints.
      }
    }

    void load();

    return () => {
      cancelled = true;
    };
  }, []);

  return (
    <p className="text-center font-mono text-[11px] text-zinc-500">
      {buildHintParts(hotkeys).join(" · ")}
    </p>
  );
}
