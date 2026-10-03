"""Listener de teclado via pynput."""

from __future__ import annotations

import logging
import os
import threading
import time

from typing import Callable

from pynput import keyboard as kb

from whisperkey.state import AppState

logger = logging.getLogger(__name__)


if os.environ.get("XDG_SESSION_TYPE") == "wayland":
    logger.warning(
        "Wayland detectado. Los atajos globales pueden no funcionar correctamente."
    )


# Cadencia del sondeo que cierra el buffer en cuanto llega la cola del audio.
_TAIL_POLL_INTERVAL_S = 0.005
# How long the "no model" notice stays on screen.
_NO_MODEL_HIDE_MS = 3000


def _finish_recording(state: AppState, overlay=None) -> None:
    """Close the recording once the audio tail has actually arrived.

    The last audio block is still in flight on the PortAudio thread when the key
    comes up, and closing the buffer immediately truncates the final word. But
    waiting out a fixed window costs that delay on every single dictation, so
    the buffer closes as soon as those blocks land and only falls back to the
    ceiling if they never do.

    The overlay switches to "transcribing" rather than hiding: the gap between
    releasing the key and seeing the text is otherwise indistinguishable from
    the application having stopped working.
    """
    if overlay is not None:
        overlay.show_processing()
    grace = state.begin_stop_grace()
    waiter = threading.Thread(
        target=_close_when_tail_captured, args=(state, grace), daemon=True
    )
    waiter.start()


def _close_when_tail_captured(state: AppState, max_wait: float) -> None:
    deadline = time.monotonic() + max_wait
    while time.monotonic() < deadline and state.is_capturing():
        time.sleep(_TAIL_POLL_INTERVAL_S)
    state.stop_recording()
    state.put_sentinel()


def no_model_message(state: AppState) -> str:
    """What to tell the user when they press a dictation key with no model loaded.

    A bare beep gave no hint about why nothing happened, nor what to do next.
    """
    if state.get_loading():
        return "El modelo de voz aún no está listo"
    if state.get_load_error() is not None:
        return "No se pudo cargar el modelo de voz. Usa Reintentar en la bandeja"
    return "No hay un modelo de voz cargado. Cárgalo desde la bandeja"


def _cancel_recording(state: AppState, overlay=None, sounds=None) -> None:
    """Discard the dictation in progress without transcribing it.

    Starting to speak and changing your mind had no exit: the only way out was
    to finish the sentence and delete the text afterwards.
    """
    logger.info("Dictado cancelado por el usuario.")
    state.reset_recording()
    if overlay is not None:
        overlay.show_cancelled()
    if sounds is not None:
        sounds.play_stop()

_active_keys: set = set()
_toggle_lock = False


def resolve_key(key_str: str):
    """Convierte string a pynput Key o KeyCode. Lanza ValueError si no reconoce la tecla."""
    key_str = key_str.strip().lower()
    try:
        return kb.Key[key_str]  # teclas especiales: caps_lock, f9, alt, shift, ctrl...
    except KeyError:
        pass
    if len(key_str) == 1:
        return kb.KeyCode.from_char(key_str)
    raise ValueError(
        f"Hotkey no reconocida: '{key_str}'. "
        "Opciones: caps_lock, f1-f12, alt, shift, ctrl, scroll_lock, etc."
    )


def start_listener(
    state: AppState,
    config: dict,
    overlay,
    sounds,
    on_load: Callable[[], None] | None = None,
    on_unload: Callable[[], None] | None = None,
) -> kb.Listener:
    """Crea e inicia el Listener de teclado.

    PTT y toggle se leen desde config["hotkeys"].
    """
    global _active_keys, _toggle_lock
    _active_keys = set()
    _toggle_lock = False

    # — Resolver teclas desde config —
    ptt_key = resolve_key(config["hotkeys"]["ptt"])

    toggle_raw = config["hotkeys"]["toggle"]
    if isinstance(toggle_raw, list):
        toggle_key = resolve_key(toggle_raw[0]) if toggle_raw else None
    else:
        toggle_key = resolve_key(toggle_raw) if toggle_raw else None

    load_model_key_str = config["hotkeys"].get("load_model_key", "").strip()
    load_model_key = resolve_key(load_model_key_str) if load_model_key_str else None

    cancel_key_str = config["hotkeys"].get("cancel", "").strip()
    cancel_key = resolve_key(cancel_key_str) if cancel_key_str else None

    logger.debug("PTT key: %s | Toggle key: %s | Load model key: %s", ptt_key, toggle_key, load_model_key)

    # Keys whose current physical press was already acted on. Holding a key
    # makes the OS repeat its keydown; without this latch every repeat would
    # replay the error beep (one thread each) or re-trigger load/unload.
    latched: set = set()

    def _run_off_hook(target: Callable[[], None], name: str) -> None:
        """Run *target* on a daemon thread so the hook callback returns at once.

        Windows silently removes a low-level keyboard hook whose callback
        stalls past LowLevelHooksTimeout, which kills every global hotkey.
        """
        threading.Thread(target=target, daemon=True, name=name).start()

    def on_press(key):
        global _toggle_lock

        if state.shutdown_event.is_set():
            return

        # — Cancelar el dictado en curso —
        # Se evalúa antes que nada y sólo mientras se graba, para no interferir
        # con el uso normal de la tecla en el resto del sistema.
        if cancel_key is not None and key == cancel_key:
            if state.is_recording():
                _cancel_recording(state, overlay, sounds)
            return

        if state.get_model() is None:
            if key == toggle_key or key == ptt_key:
                if key not in latched:
                    latched.add(key)
                    sounds.play_error()
                    if overlay is not None:
                        overlay.show_error(
                            no_model_message(state), auto_hide_ms=_NO_MODEL_HIDE_MS
                        )
                return
            # Allow load_model_key to work even when model is not loaded.

        # — PTT: push-to-talk —
        if key == ptt_key:
            if not state.get_ptt():
                state.set_ptt(True)
                sounds.play_start()
                overlay.show_ptt()

        # — Toggle single key —
        if toggle_key is not None and key == toggle_key and not _toggle_lock:
            _toggle_lock = True
            new_toggle = not state.get_toggle()
            state.set_toggle(new_toggle)
            if new_toggle:
                sounds.play_start()
                overlay.show_toggle()
                logger.info("Toggle ON")
            else:
                _finish_recording(state, overlay)
                sounds.play_stop()
                logger.info("Toggle OFF")

        # — Load/unload model key —
        if load_model_key is not None and key == load_model_key:
            if key in latched:
                return
            latched.add(key)
            if state.get_model() is None:
                logger.info("Cargando modelo por hotkey...")
                state.set_load_requested(True)
                if on_load is not None:
                    on_load()
            else:
                logger.info("Descargando modelo por hotkey...")
                state.set_unload_requested(True)
                if on_unload is not None:
                    # stop() waits for the server process; never do that here.
                    _run_off_hook(on_unload, "whisperkey-unload")

    def on_release(key):
        global _toggle_lock

        # Re-arm before the shutdown check so a latch never outlives its press.
        latched.discard(key)

        if state.shutdown_event.is_set():
            return

        # — PTT: fin push-to-talk —
        if key == ptt_key and state.get_ptt():
            _finish_recording(state, overlay)
            sounds.play_stop()

        # — Resetear toggle lock al soltar la tecla —
        if toggle_key is not None and key == toggle_key:
            _toggle_lock = False

    listener = kb.Listener(on_press=on_press, on_release=on_release)
    listener.start()
    return listener

