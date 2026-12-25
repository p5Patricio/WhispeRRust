"""Hotkey names: capture, friendly display and conflict checks.

Hotkeys are stored in config.toml with pynput names (``caps_lock``, ``ctrl_l``,
``f9``) because that is what the listener resolves. Users should never have to
read those: this module maps them to plain Spanish for the UI and back.
Pure functions, no Tk, so they stay trivially testable.
"""

from __future__ import annotations

# pynput name -> text shown to the user.
_FRIENDLY: dict[str, str] = {
    "caps_lock": "Bloq Mayús",
    "scroll_lock": "Bloq Despl",
    "num_lock": "Bloq Num",
    "pause": "Pausa",
    "print_screen": "Impr Pant",
    "esc": "Esc",
    "space": "Espacio",
    "tab": "Tab",
    "enter": "Enter",
    "backspace": "Retroceso",
    "delete": "Supr",
    "insert": "Insert",
    "home": "Inicio",
    "end": "Fin",
    "page_up": "Re Pág",
    "page_down": "Av Pág",
    "up": "Flecha arriba",
    "down": "Flecha abajo",
    "left": "Flecha izquierda",
    "right": "Flecha derecha",
    "menu": "Menú",
    "ctrl": "Ctrl",
    "ctrl_l": "Ctrl izquierdo",
    "ctrl_r": "Ctrl derecho",
    "alt": "Alt",
    "alt_l": "Alt izquierdo",
    "alt_r": "Alt derecho",
    "alt_gr": "Alt Gr",
    "shift": "Mayús",
    "shift_l": "Mayús izquierda",
    "shift_r": "Mayús derecha",
    "cmd": "Windows",
    "cmd_l": "Windows izquierda",
    "cmd_r": "Windows derecha",
}

_FROM_FRIENDLY: dict[str, str] = {v.lower(): k for k, v in _FRIENDLY.items()}


def first_key(value) -> str:
    """First key of a config value that may be a list (``toggle`` once allowed one)."""
    if isinstance(value, (list, tuple)):
        return value[0] if value else ""
    return value or ""


def friendly_key_name(stored: str) -> str:
    """Text to show for the stored (pynput) key name *stored*."""
    key = (stored or "").strip()
    if not key:
        return ""
    lowered = key.lower()
    if lowered in _FRIENDLY:
        return _FRIENDLY[lowered]
    if len(lowered) >= 2 and lowered[0] == "f" and lowered[1:].isdigit():
        return lowered.upper()  # f9 -> F9
    if len(key) == 1:
        return key.upper()
    return key


def stored_key_name(text: str) -> str:
    """Stored (pynput) name for what the user sees or typed in a key field.

    Accepts both friendly text ("Bloq Mayús") and raw names ("caps_lock").
    """
    cleaned = (text or "").strip().lower()
    if not cleaned:
        return ""
    if cleaned in _FROM_FRIENDLY:
        return _FROM_FRIENDLY[cleaned]
    return cleaned.replace(" ", "_")


def captured_key_name(key) -> str | None:
    """Stored name for a pynput key event, or None when it cannot be used.

    Keys without a name or printable character (dead keys, raw virtual-key
    codes such as ``<65>``, control characters from Ctrl+letter) are refused
    instead of being stored as something the listener cannot resolve.
    """
    char = getattr(key, "char", None)
    if char is not None:
        if len(char) == 1 and char.isprintable() and not char.isspace():
            return char.lower()
        return None
    name = str(key).replace("Key.", "")
    if not name or name.startswith("<") or name.startswith("'"):
        return None
    return name.lower()


def is_valid_key(stored: str) -> bool:
    """True when the listener can resolve *stored* to a key."""
    from whisperkey.hotkeys import resolve_key

    try:
        resolve_key(stored)
    except ValueError:
        return False
    return True


def find_hotkey_conflict(
    ptt: str, toggle: str, cancel: str = "", extra: str = "",
) -> tuple[str, str] | None:
    """First pair of roles that share a key, as ``(role_a, role_b)``.

    Roles are the ids ``ptt``, ``toggle``, ``cancel`` and ``extra``. Empty
    values are "not assigned" and never conflict. Names are compared in their
    stored form, so "F9" and "f9" count as the same key.
    """
    roles = [
        ("ptt", stored_key_name(ptt)),
        ("toggle", stored_key_name(toggle)),
        ("cancel", stored_key_name(cancel)),
        ("extra", stored_key_name(extra)),
    ]
    for i, (role_a, key_a) in enumerate(roles):
        if not key_a:
            continue
        for role_b, key_b in roles[i + 1:]:
            if key_a == key_b:
                return role_a, role_b
    return None

