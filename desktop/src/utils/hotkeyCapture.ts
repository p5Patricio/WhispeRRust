const MODIFIER_CODES = new Set([
  "ControlLeft",
  "ControlRight",
  "ShiftLeft",
  "ShiftRight",
  "AltLeft",
  "AltRight",
  "MetaLeft",
  "MetaRight",
  "OSLeft",
  "OSRight",
]);

const SPECIAL_CODE_MAP: Record<string, string> = {
  Escape: "esc",
  Space: "space",
  Enter: "enter",
  Tab: "tab",
  Backspace: "backspace",
  Insert: "insert",
  Delete: "delete",
  Home: "home",
  End: "end",
  PageUp: "page_up",
  PageDown: "page_down",
  Pause: "pause",
  ScrollLock: "scroll_lock",
  CapsLock: "caps_lock",
  NumLock: "num_lock",
  PrintScreen: "print_screen",
  ContextMenu: "menu",
  ArrowUp: "up",
  ArrowDown: "down",
  ArrowLeft: "left",
  ArrowRight: "right",
  NumpadAdd: "numpad_add",
  NumpadSubtract: "numpad_subtract",
  NumpadMultiply: "numpad_multiply",
  NumpadDivide: "numpad_divide",
  NumpadDecimal: "numpad_decimal",
  NumpadEnter: "numpad_enter",
  NumpadEqual: "numpad_equal",
  NumpadComma: "numpad_comma",
};

function mapCodeToToken(code: string): string | null {
  if (code in SPECIAL_CODE_MAP) {
    return SPECIAL_CODE_MAP[code];
  }
  const fnMatch = /^F([1-9]|1\d|2[0-4])$/.exec(code);
  if (fnMatch) {
    return `f${fnMatch[1]}`;
  }
  const letterMatch = /^Key([A-Z])$/.exec(code);
  if (letterMatch) {
    return letterMatch[1].toLowerCase();
  }
  const digitMatch = /^Digit([0-9])$/.exec(code);
  if (digitMatch) {
    return digitMatch[1];
  }
  const numpadDigitMatch = /^Numpad([0-9])$/.exec(code);
  if (numpadDigitMatch) {
    return `numpad${numpadDigitMatch[1]}`;
  }
  return null;
}

/**
 * Maps a DOM `KeyboardEvent` to a hotkey string accepted by `hotkeys.rs::parse_shortcut`.
 * Returns `null` for lone modifier keys or unsupported physical codes.
 */
export function keyboardEventToHotkeyToken(event: KeyboardEvent): string | null {
  if (MODIFIER_CODES.has(event.code)) {
    return null;
  }

  const keyToken = mapCodeToToken(event.code);
  if (!keyToken) {
    return null;
  }

  const parts: string[] = [];
  if (event.ctrlKey) parts.push("ctrl");
  if (event.shiftKey) parts.push("shift");
  if (event.altKey) parts.push("alt");
  if (event.metaKey) parts.push("win");
  parts.push(keyToken);

  return parts.join("+");
}
