"""Persistent, non-blocking notice shown when the voice model cannot be loaded."""

from __future__ import annotations

import logging
import tkinter as tk
from typing import Callable

try:
    import customtkinter as ctk
except ImportError:  # pragma: no cover
    ctk = None  # type: ignore[assignment]

from whisperkey import theme
from whisperkey.errors import LoadFailure

log = logging.getLogger(__name__)

# The one dialog that may be open. A second failure updates it instead of
# stacking another window on top.
_open: dict[str, object] = {}


def show_load_failure(
    root: tk.Tk | None,
    failure: LoadFailure,
    on_retry: Callable[[], None],
) -> None:
    """Show *failure* with a "Reintentar" action. MAIN THREAD ONLY.

    The window is not modal: the app keeps working and the user can leave it
    open or close it. Callers on other threads must go through ``root.after``.
    """
    if ctk is None:
        log.warning("customtkinter no disponible; sin aviso de error de carga")
        return

    existing = _open.get("window")
    if existing is not None:
        try:
            _open["label"].configure(text=failure.message)  # type: ignore[attr-defined]
            existing.lift()  # type: ignore[attr-defined]
            return
        except Exception:
            _open.clear()

    dialog = ctk.CTkToplevel(root)
    dialog.title("WhisperKey")
    dialog.geometry("420x190")
    dialog.resizable(False, False)
    dialog.attributes("-topmost", True)

    def _close() -> None:
        _open.clear()
        dialog.destroy()

    def _retry() -> None:
        _close()
        on_retry()

    dialog.protocol("WM_DELETE_WINDOW", _close)

    ctk.CTkLabel(
        dialog,
        text="No se pudo preparar el modelo de voz",
        font=ctk.CTkFont(size=15, weight="bold"),
    ).pack(pady=(18, 6), padx=20, anchor="w")
    label = ctk.CTkLabel(
        dialog,
        text=failure.message,
        wraplength=380,
        justify="left",
        text_color=theme.TEXT_MUTED,
    )
    label.pack(padx=20, anchor="w")

    buttons = ctk.CTkFrame(dialog, fg_color="transparent")
    buttons.pack(side="bottom", pady=16)
    ctk.CTkButton(buttons, text="Reintentar", command=_retry, width=150).pack(
        side="left", padx=6
    )
    ctk.CTkButton(
        buttons,
        text="Cerrar",
        command=_close,
        width=100,
        fg_color="transparent",
        hover_color=theme.BG_HOVER,
        text_color=theme.TEXT_MUTED,
        border_width=1,
        border_color=theme.BORDER,
    ).pack(side="left", padx=6)

    _open["window"] = dialog
    _open["label"] = label
