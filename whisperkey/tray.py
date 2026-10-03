"""Icono de bandeja del sistema via pystray."""

from __future__ import annotations

import logging
import pathlib
import sys
import threading
import time
import tkinter as tk
from typing import Callable

from PIL import Image, ImageDraw

from whisperkey.state import AppState

logger = logging.getLogger(__name__)


def _assets_dir() -> pathlib.Path:
    """Devuelve el directorio de íconos, compatible con PyInstaller y desarrollo."""
    if getattr(sys, "frozen", False) and hasattr(sys, "_MEIPASS"):
        # PyInstaller bundle (onedir — _MEIPASS apunta a _internal/)
        return pathlib.Path(sys._MEIPASS) / "assets" / "icons"
    return pathlib.Path(__file__).parent.parent / "assets" / "icons"


# Pixel sizes shipped in assets/icons (tools/generate_icons.py is the source of truth).
TRAY_ICON_SIZES = (16, 20, 24, 32, 48)
_DEFAULT_ICON_SIZE = 32
_DEFAULT_THEME = "dark"  # white glyph, for dark taskbars


def tray_icon_filename(status: str, theme: str, size: int) -> str:
    """File name of a tray icon, e.g. ``tray_ready_dark_24.png``."""
    return f"tray_{status}_{theme}_{size}.png"


_FALLBACK_COLORS = {
    "idle": "gray",
    "loading": "yellow",
    "ready": "green",
    "error": "red",
}


def _icon_for(status: str) -> Image.Image:
    """Tray image for *status* (dark-taskbar variant at the default size)."""
    name = tray_icon_filename(status, _DEFAULT_THEME, _DEFAULT_ICON_SIZE)
    return _load_icon(name, _FALLBACK_COLORS.get(status, "gray"))


def _load_icon(name: str, fallback_color: str) -> Image.Image:
    """Carga un ícono desde *assets/icons/* o genera un cuadrado de fallback."""
    path = _assets_dir() / name
    if path.exists():
        return Image.open(path).convert("RGBA")
    image = Image.new("RGB", (64, 64), fallback_color)
    d = ImageDraw.Draw(image)
    d.rectangle([16, 16, 48, 48], fill="white")
    return image


def tray_status(state: AppState) -> str:
    """One of "loading", "ready", "error" or "idle" for the tray icon and menu."""
    if state.get_loading():
        return "loading"
    if state.get_model() is not None:
        return "ready"
    if state.get_load_error() is not None:
        return "error"
    return "idle"


def _update_tray_icon(icon, state: AppState, config: dict | None = None) -> None:
    ptt_key = config["hotkeys"]["ptt"] if config else "PTT"
    status = tray_status(state)
    if status == "loading":
        icon.icon = _icon_for("loading")
        icon.title = "WhisperKey \u2014 Cargando modelo..."
    elif status == "ready":
        icon.icon = _icon_for("ready")
        icon.title = f"WhisperKey \u2014 Listo | PTT: {ptt_key}"
    elif status == "error":
        icon.icon = _icon_for("error")
        failure = state.get_load_error()
        icon.title = f"WhisperKey \u2014 {failure.tray}. Clic derecho: Reintentar carga"
    else:
        icon.icon = _icon_for("idle")
        icon.title = "WhisperKey \u2014 Sin modelo (clic derecho para cargar)"


def start_tray(
    state: AppState,
    config: dict,
    on_load: Callable[[], None],
    on_unload: Callable[[], None],
    on_quit: Callable[[object], None],
    master: tk.Tk | None = None,
) -> None:
    """Crea el icono de bandeja y lo ejecuta. NO bloquea — debe llamarse desde un thread daemon."""

    import pystray

    icon = pystray.Icon(
        "WhisperKey",
        _icon_for("idle"),
        "WhisperKey \u2014 Sin modelo (clic derecho para cargar)",
    )

    def _load(_icon, _item):
        on_load()

    def _unload(_icon, _item):
        on_unload()

    def _quit(_icon, _item):
        state.shutdown_event.set()
        on_quit(_icon)

    def _settings(_icon, _item):
        if master is not None:
            master.after(0, _open_settings)

    def _restart() -> None:
        """Start a replacement process, then shut this one down cleanly.

        The replacement waits for the single-instance lock, which the normal
        quit path releases. If it cannot be started the app keeps running and
        the error reaches the settings window.
        """
        from whisperkey.restart import spawn_replacement

        spawn_replacement()
        # on_quit joins worker threads: keep that off the Tk thread.
        threading.Thread(
            target=_quit, args=(icon, None), daemon=True, name="restart-quit"
        ).start()

    def _open_settings() -> None:
        try:
            from whisperkey import config as config_module
            from whisperkey.settings_gui import SettingsGUI

            # Show what is saved (a change postponed with "Más tarde" must not
            # look lost) but compare against what the app is running with.
            try:
                saved = config_module.load_config()
            except Exception as exc:
                logger.warning("No se pudo releer la configuración: %s", exc)
                saved = config
            SettingsGUI(
                master=master, config=saved, on_restart=_restart, running_config=config
            )
        except Exception as exc:
            logger.warning("No se pudo abrir SettingsGUI: %s", exc)

    def _build_menu() -> pystray.Menu:
        """Construye el menú dinámicamente según el estado del modelo."""
        items: list = []
        if state.get_model() is not None:
            items.append(pystray.MenuItem("Descargar modelo", _unload))
        elif state.get_load_error() is not None:
            items.append(pystray.MenuItem("Reintentar carga", _load))
        else:
            items.append(pystray.MenuItem("Cargar modelo", _load))
        items.append(pystray.MenuItem("Configuración", _settings))
        items.append(pystray.MenuItem("Salir", _quit))
        return pystray.Menu(*items)

    # Menú inicial
    icon.menu = _build_menu()

    def _poll_state() -> None:
        """Actualiza el ícono y el menú de bandeja cuando cambia el estado del modelo."""
        last_status: str | None = None
        while not state.shutdown_event.is_set():
            current = tray_status(state)
            if current != last_status:
                try:
                    _update_tray_icon(icon, state, config)
                    icon.menu = _build_menu()
                except Exception:
                    pass
                last_status = current
            # Esperar el evento en lugar de dormir: así el hilo termina apenas
            # se pide el cierre, en vez de seguir girando hasta medio segundo.
            if state.shutdown_event.wait(0.5):
                return

    poller = threading.Thread(target=_poll_state, daemon=True, name="tray-poller")
    poller.start()
    logger.info("Tray iniciado.")
    try:
        icon.run()
    except Exception as exc:
        logger.warning(
            "No se pudo iniciar el icono de bandeja: %s. Continuando sin tray...",
            exc,
        )
        state.shutdown_event.wait()
