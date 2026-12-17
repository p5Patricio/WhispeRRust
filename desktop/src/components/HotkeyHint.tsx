import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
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
  num_lock: "Num Lock",
  numlock: "Num Lock",
  print_screen: "Print Screen",
  printscreen: "Print Screen",
  prtsc: "Print Screen",
  prtscr: "Print Screen",
  menu: "Menu",
  context_menu: "Menu",
  contextmenu: "Menu",
  up: "Up",
  arrow_up: "Up",
  arrowup: "Up",
  down: "Down",
  arrow_down: "Down",
  arrowdown: "Down",
  left: "Left",
  arrow_left: "Left",
  arrowleft: "Left",
  right: "Right",
  arrow_right: "Right",
  arrowright: "Right",
  numpad0: "Numpad 0",
  numpad_0: "Numpad 0",
  num0: "Numpad 0",
  numpad1: "Numpad 1",
  numpad_1: "Numpad 1",
  num1: "Numpad 1",
  numpad2: "Numpad 2",
  numpad_2: "Numpad 2",
  num2: "Numpad 2",
  numpad3: "Numpad 3",
  numpad_3: "Numpad 3",
  num3: "Numpad 3",
  numpad4: "Numpad 4",
  numpad_4: "Numpad 4",
  num4: "Numpad 4",
  numpad5: "Numpad 5",
  numpad_5: "Numpad 5",
  num5: "Numpad 5",
  numpad6: "Numpad 6",
  numpad_6: "Numpad 6",
  num6: "Numpad 6",
  numpad7: "Numpad 7",
  numpad_7: "Numpad 7",
  num7: "Numpad 7",
  numpad8: "Numpad 8",
  numpad_8: "Numpad 8",
  num8: "Numpad 8",
  numpad9: "Numpad 9",
  numpad_9: "Numpad 9",
  num9: "Numpad 9",
  numpad_add: "Numpad +",
  numpadadd: "Numpad +",
  numpad_subtract: "Numpad -",
  numpadsubtract: "Numpad -",
  numpad_multiply: "Numpad *",
  numpadmultiply: "Numpad *",
  numpad_divide: "Numpad /",
  numpaddivide: "Numpad /",
  numpad_decimal: "Numpad .",
  numpaddecimal: "Numpad .",
  numpad_enter: "Numpad Enter",
  numpadenter: "Numpad Enter",
  numpad_equal: "Numpad =",
  numpadequal: "Numpad =",
  numpad_comma: "Numpad ,",
  numpadcomma: "Numpad ,",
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
    let unlisten: UnlistenFn | undefined;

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

  return (
    <p className="text-center font-mono text-[11px] text-zinc-500">
      {buildHintParts(hotkeys).join(" · ")}
    </p>
  );
}
