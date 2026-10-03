"""Pure logic behind the settings window: labels, validation and change detection.

Kept free of Tk so the rules (what the user reads, what is stored, what blocks a
save, what needs a restart) can be tested without opening a window.
"""

from __future__ import annotations

from typing import Mapping

from whisperkey.downloads import format_size_mb, model_download_mb
from whisperkey.keys import find_hotkey_conflict, is_valid_key, stored_key_name

# Field names as the user reads them. Shared by the form and the error messages
# so a message always names the label the user can see.
FIELD_PTT = "Mantener para hablar"
FIELD_TOGGLE = "Pulsar para empezar y terminar"
FIELD_CANCEL = "Cancelar dictado"
FIELD_LOAD_MODEL = "Activar o desactivar el reconocimiento de voz"
FIELD_CHANNELS = "Canales de audio"
FIELD_FONT_SIZE = "Tamaño del texto"

_ROLE_LABELS = {
    "ptt": FIELD_PTT,
    "toggle": FIELD_TOGGLE,
    "cancel": FIELD_CANCEL,
    "extra": FIELD_LOAD_MODEL,
}

FONT_SIZE_RANGE = (8, 48)

# ---------------------------------------------------------------------------
# Model labels
# ---------------------------------------------------------------------------

AUTO_MODEL_LABEL = "Automático (recomendado)"

# Models offered in the dropdown, in order. Stored values never change.
MODEL_ORDER = ("auto", "tiny", "base", "small", "medium", "large-v3")

_MODEL_DESCRIPTIONS = {
    "tiny": "Muy rápido, menos preciso",
    "base": "Rápido",
    "small": "Equilibrado",
    "medium": "Preciso, necesita un buen equipo",
    "large-v3": "Máxima calidad, lento sin placa NVIDIA",
}


def model_label(name: str) -> str:
    """Plain label for stored model *name*, with its download size."""
    if name == "auto":
        return AUTO_MODEL_LABEL
    description = _MODEL_DESCRIPTIONS.get(name, name)
    size_mb = model_download_mb(name)
    if size_mb is None:
        return description
    return f"{description} · {format_size_mb(size_mb)}"


def model_choices(current: str | None = None) -> list[tuple[str, str]]:
    """``(stored value, label)`` pairs for the dropdown.

    A valid model that is not in the standard list (for instance
    ``large-v3-turbo`` set by hand in config.toml) is appended so opening and
    saving the window does not silently replace it.
    """
    names = list(MODEL_ORDER)
    if current and current not in names:
        names.append(current)
    return [(name, model_label(name)) for name in names]


def model_value(
    label: str, choices: list[tuple[str, str]] | None = None, default: str = "auto"
) -> str:
    """Stored model name for a dropdown *label* (the inverse of model_label)."""
    for name, shown in choices if choices is not None else model_choices():
        if shown == label:
            return name
    return default


def model_status_text(resolved: str, downloaded: bool) -> str:
    """Status line under the model dropdown."""
    if downloaded:
        return "Descargado y listo para dictar."
    size_mb = model_download_mb(resolved)
    size = f" (unos {format_size_mb(size_mb)})" if size_mb is not None else ""
    return (
        f"Se descargará{size} la próxima vez que abras WhisperKey. "
        "Necesitas conexión a internet."
    )


# ---------------------------------------------------------------------------
# Overlay position labels
# ---------------------------------------------------------------------------

POSITION_CHOICES = (
    ("bottom-right", "Abajo a la derecha"),
    ("bottom-left", "Abajo a la izquierda"),
    ("top-right", "Arriba a la derecha"),
    ("top-left", "Arriba a la izquierda"),
)


def position_label(value: str) -> str:
    """Label for a stored position; unknown values fall back to the default."""
    for stored, label in POSITION_CHOICES:
        if stored == value:
            return label
    return POSITION_CHOICES[0][1]


def position_value(label: str) -> str:
    """Stored position for a dropdown *label*; unknown text falls back to the default."""
    for stored, shown in POSITION_CHOICES:
        if shown == label:
            return stored
    return POSITION_CHOICES[0][0]


# ---------------------------------------------------------------------------
# Validation
# ---------------------------------------------------------------------------


class SettingsInputError(ValueError):
    """A form value the user must fix. ``str(exc)`` is a plain Spanish message."""


def _int_field(raw: str, label: str, low: int, high: int) -> int:
    try:
        value = int(str(raw).strip())
    except ValueError:
        value = None
    if value is None or not (low <= value <= high):
        raise SettingsInputError(
            f"«{label}» debe ser un número entero entre {low} y {high}."
        )
    return value


def _key_field(raw: str, label: str, required: bool) -> str:
    stored = stored_key_name(raw)
    if not stored:
        if required:
            raise SettingsInputError(
                f"Falta la tecla de «{label}». Usa «Elegir tecla» para asignarla."
            )
        return ""
    if not is_valid_key(stored):
        raise SettingsInputError(
            f"La tecla de «{label}» no es válida. Usa «Elegir tecla» para asignarla."
        )
    return stored


def validate_form(raw: Mapping[str, str]) -> dict[str, dict]:
    """Check the free-text fields and return the values to store.

    *raw* holds the strings as typed: ``channels``, ``font_size``, ``ptt``,
    ``toggle``, ``cancel`` and ``load_model_key``. Raises SettingsInputError
    naming the first field that needs fixing; nothing is saved in that case.
    """
    channels = _int_field(raw.get("channels", ""), FIELD_CHANNELS, 1, 2)
    font_size = _int_field(raw.get("font_size", ""), FIELD_FONT_SIZE, *FONT_SIZE_RANGE)

    ptt = _key_field(raw.get("ptt", ""), FIELD_PTT, required=True)
    toggle = _key_field(raw.get("toggle", ""), FIELD_TOGGLE, required=True)
    cancel = _key_field(raw.get("cancel", ""), FIELD_CANCEL, required=False)
    load_model_key = _key_field(
        raw.get("load_model_key", ""), FIELD_LOAD_MODEL, required=False
    )

    conflict = find_hotkey_conflict(ptt, toggle, cancel, load_model_key)
    if conflict is not None:
        first, second = (_ROLE_LABELS[role] for role in conflict)
        raise SettingsInputError(
            f"«{first}» y «{second}» usan la misma tecla. Elige teclas distintas."
        )

    return {
        "audio": {"channels": channels},
        "overlay": {"font_size": font_size},
        "hotkeys": {
            "ptt": ptt,
            "toggle": toggle,
            "cancel": cancel,
            "load_model_key": load_model_key,
        },
    }


# ---------------------------------------------------------------------------
# Restart detection
# ---------------------------------------------------------------------------

# Settings that are read once at startup. Everything else (notification sounds,
# autostart) is applied immediately and never asks for a restart.
RESTART_SETTINGS: tuple[tuple[str, str, str], ...] = (
    ("model", "name", "Modelo de voz"),
    ("audio", "device", "Micrófono"),
    ("audio", "channels", FIELD_CHANNELS),
    ("hotkeys", "ptt", f"Tecla «{FIELD_PTT}»"),
    ("hotkeys", "toggle", f"Tecla «{FIELD_TOGGLE}»"),
    ("hotkeys", "cancel", f"Tecla «{FIELD_CANCEL}»"),
    ("hotkeys", "load_model_key", f"Tecla «{FIELD_LOAD_MODEL}»"),
    ("overlay", "enabled", "Mostrar el indicador"),
    ("overlay", "position", "Posición del indicador"),
    ("overlay", "opacity", "Opacidad del indicador"),
    ("overlay", "font_size", "Tamaño del texto del indicador"),
)


def _comparable(value):
    """Normalize a config value so equal settings compare equal."""
    if isinstance(value, (list, tuple)):
        value = value[0] if len(value) == 1 else tuple(value)
    if isinstance(value, str):
        return value.strip().lower()
    if isinstance(value, float):
        return round(value, 2)
    return value


def restart_required_changes(old: Mapping, new: Mapping) -> list[str]:
    """Labels of the settings that differ between *old* and *new* and need a restart.

    *old* should be the configuration the running app started with, not the
    last saved file: a change saved earlier and postponed ("Más tarde") is
    still pending until the app actually restarts.
    """
    changed: list[str] = []
    for section, key, label in RESTART_SETTINGS:
        before = _comparable(old.get(section, {}).get(key, ""))
        after = _comparable(new.get(section, {}).get(key, ""))
        if before != after:
            changed.append(label)
    return changed
