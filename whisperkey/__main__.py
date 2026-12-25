"""Composition root de WhisperKey."""

from __future__ import annotations

import logging
import pathlib
import sys
import threading
from logging.handlers import RotatingFileHandler
from typing import NoReturn

from whisperkey import config as config_module
from whisperkey import sounds
from whisperkey import theme
from whisperkey.audio import start_stream, stop_stream
from whisperkey.hotkeys import start_listener
from whisperkey.injection import inject_text
from whisperkey.overlay import RecordingOverlay
from whisperkey.platform import get_platform
from whisperkey.restart import acquire_lock_for_start
from whisperkey.state import AppState
from whisperkey.transcription import (
    SerialWorker,
    load_model,
    transcription_worker,
    unload_model,
)
from whisperkey.tray import start_tray

log = logging.getLogger(__name__)

try:
    import customtkinter as ctk

    _CTK_AVAILABLE = True
except ImportError:  # pragma: no cover
    _CTK_AVAILABLE = False


class StartupError(Exception):
    """Fallo de arranque con un mensaje pensado para mostrarse al usuario."""


def _start_input(state, config, overlay, sounds, on_load, on_unload):
    """Inicia el stream de audio y el listener de teclado.

    En el build ventana (pythonw / PyInstaller) no hay consola: una excepción
    aquí mataba la aplicación sin ningún aviso. Se convierte en StartupError
    con un mensaje accionable para que el llamador lo muestre.
    """
    try:
        stream = start_stream(state, config, overlay)
    except Exception as exc:
        log.exception("No se pudo iniciar la captura de audio")
        raise StartupError(
            "No se pudo abrir el micrófono. Conecta uno o revisa los permisos "
            "de micrófono de Windows y vuelve a abrir WhisperKey.\n\n"
            f"Detalle: {exc}"
        ) from exc

    try:
        listener = start_listener(
            state, config, overlay, sounds, on_load=on_load, on_unload=on_unload
        )
    except Exception as exc:
        log.exception("No se pudo iniciar el listener de teclado")
        try:
            stop_stream(stream)
        except Exception as stop_exc:
            log.warning("Error al detener stream de audio: %s", stop_exc)
        raise StartupError(
            "La tecla configurada para los atajos no es válida o no se pudo "
            "registrar. Revisa la sección [hotkeys] de config.toml y vuelve a "
            f"abrir WhisperKey.\n\nDetalle: {exc}"
        ) from exc

    return stream, listener


def _fail_startup(message: str, root, platform, instance_lock) -> NoReturn:
    """Muestra el error al usuario, libera recursos y termina con código 1."""
    try:
        from tkinter import messagebox

        messagebox.showerror("WhisperKey", message, parent=root)
    except Exception as exc:
        log.warning("No se pudo mostrar el diálogo de error: %s", exc)
    try:
        platform.release_single_instance_lock(instance_lock)
    except Exception as exc:
        log.warning("Error al liberar el lock de instancia única: %s", exc)
    try:
        root.destroy()
    except Exception:
        pass
    sys.exit(1)


def _load_config_or_fail(config_path, root, platform, instance_lock) -> dict:
    """Load the config or show why it could not be loaded and exit.

    Any failure ends in the dialog, not only ValueError: validation imports
    the keyboard layer lazily, so an ImportError there would otherwise escape
    and the windowed build would exit without a word.
    """
    try:
        return config_module.load_config(str(config_path))
    except Exception as exc:
        if isinstance(exc, ValueError):
            log.error("Configuración inválida: %s", exc)
        else:
            log.exception("No se pudo cargar la configuración")
        _fail_startup(
            f"La configuración no es válida: {exc}\n\n"
            f"Corrige {config_path} y vuelve a abrir WhisperKey.",
            root,
            platform,
            instance_lock,
        )


def _run_onboarding(root, wizard_factory) -> None:
    """Show the first-run wizard and block until it closes.

    The root window stays withdrawn: showing it left an empty window next to
    the wizard. The wait uses ``root.mainloop()`` rather than
    ``wait_window()``: the wizard's worker threads (key capture, mic test,
    hardware probe) hand results to Tk with ``after()``, and tkinter only
    accepts calls from other threads while ``mainloop()`` is dispatching.
    Under ``wait_window()`` those calls raised and the key capture never
    completed.
    """
    wizard = wizard_factory(master=root)
    window = getattr(wizard, "_window", None)
    if window is None:
        return

    def _on_destroy(event) -> None:
        # <Destroy> also fires for every child widget of the window.
        if event.widget is window:
            root.quit()

    window.bind("<Destroy>", _on_destroy, add="+")
    try:
        window.lift()
        window.focus_force()
    except Exception as exc:
        log.debug("No se pudo traer el asistente al frente: %s", exc)
    root.mainloop()


def main() -> None:
    # Ocultar consola en Windows cuando corre desde pythonw.exe (sin consola).
    # Si se ejecuta desde python.exe, preservar la consola para poder debuguear.
    if sys.platform == "win32" and "pythonw" in sys.executable.lower():
        try:
            import ctypes
            ctypes.windll.kernel32.FreeConsole()
        except Exception:
            pass

    # Configurar logging a consola y a archivo en ~/.whisperkey/whisperkey.log
    log_dir = pathlib.Path.home() / ".whisperkey"
    log_dir.mkdir(parents=True, exist_ok=True)
    log_file = log_dir / "whisperkey.log"

    # Rotating: the app runs for days at a time and an unbounded log file is a
    # slow disk leak on the user's machine.
    file_handler = RotatingFileHandler(
        log_file, maxBytes=1_000_000, backupCount=3, encoding="utf-8"
    )
    file_handler.setLevel(logging.INFO)
    formatter = logging.Formatter("%(asctime)s %(levelname)s %(message)s")
    file_handler.setFormatter(formatter)

    logging.basicConfig(
        level=logging.INFO,
        format="%(asctime)s %(levelname)s %(message)s",
        handlers=[logging.StreamHandler(), file_handler],
    )

    # ------------------------------------------------------------------
    # Single Instance Lock
    # ------------------------------------------------------------------
    platform = get_platform()
    # After "Reiniciar ahora" the previous instance is still shutting down and
    # holds the lock for a moment: a restart waits for it, a normal launch doesn't.
    is_single, instance_lock = acquire_lock_for_start(platform)
    if not is_single:
        log.warning("WhisperKey ya se encuentra en ejecución. Saliendo de la segunda instancia.")
        sys.exit(0)

    # ------------------------------------------------------------------
    # Single Tk instance rule — root siempre oculto
    # ------------------------------------------------------------------
    # El tema se instala antes de crear la raíz: customtkinter lee la paleta
    # al construir cada widget, no después.
    theme.apply()

    if _CTK_AVAILABLE:
        root = ctk.CTk()
    else:
        import tkinter as tk

        root = tk.Tk()
    root.withdraw()

    config_path = pathlib.Path(config_module.get_config_path())
    first_run = config_module.is_first_run(str(config_path))

    config_module.migrate_config_if_needed()

    config = _load_config_or_fail(config_path, root, platform, instance_lock)

    if first_run and sys.platform == "darwin":
        log.warning(
            "macOS: Para que WhisperKey funcione correctamente, concedé permisos de "
            "Accesibilidad a la terminal/IDE desde la que se ejecuta "
            "(Preferencias del Sistema > Seguridad y Privacidad > Accesibilidad)."
        )

    # ------------------------------------------------------------------
    # Onboarding (primer uso)
    # ------------------------------------------------------------------
    if first_run:
        if _CTK_AVAILABLE:
            from whisperkey.onboarding import OnboardingWizard

            _run_onboarding(root, OnboardingWizard)
        else:
            # write_config rebuilds the file from the template, so pass the full
            # config: a partial dict would reset every other setting to defaults.
            config_module.write_config(
                str(config_path),
                config_module._deep_merge(config, {"app": {"first_run": False}}),
            )

    # Recargar configuración actualizada tras el onboarding
    config = _load_config_or_fail(config_path, root, platform, instance_lock)

    sounds.set_enabled(config["audio"].get("notification_sounds", True))

    log.info(
        "WhisperKey iniciando... PTT: %s | Toggle: %s",
        config["hotkeys"]["ptt"],
        config["hotkeys"]["toggle"],
    )

    # ------------------------------------------------------------------
    # Chequeo de actualizaciones asincrónico
    # ------------------------------------------------------------------
    def _run_updater_check():
        try:
            from whisperkey.updater import check_update, show_update_dialog
            is_newer, version, url, changelog = check_update()
            if is_newer:
                log.info("Nueva versión disponible: %s", version)
                root.after(0, lambda: show_update_dialog(root, version, url, changelog))
        except Exception as exc:
            log.warning("No se pudo verificar actualizaciones: %s", exc)

    threading.Thread(target=_run_updater_check, daemon=True).start()

    queue_maxsize = config["audio"].get("queue_maxsize", 100)
    state = AppState(audio_queue_maxsize=queue_maxsize)
    overlay = RecordingOverlay(config)

    def _show_load_failure(failure) -> None:
        """Offer a retry for a failed load. Safe from any thread."""
        from whisperkey.failure_dialog import show_load_failure

        # Tk windows may only be built on the main thread.
        root.after(0, lambda: show_load_failure(root, failure, _do_load))

    # Load and unload requests share one worker so they run in the order issued.
    model_worker = SerialWorker("whisperkey-model")

    def _do_load() -> None:
        model_worker.submit(
            load_model, state, config, sounds, overlay, on_failure=_show_load_failure
        )

    def _do_unload() -> None:
        model_worker.submit(unload_model, state)

    # Audio stream (siempre activo) y listener de teclado. Se inician antes del
    # worker y del loader para que un fallo salga limpio, sin un servidor a medio
    # arrancar que haya que desmontar.
    try:
        stream, listener = _start_input(
            state,
            config,
            overlay,
            sounds,
            on_load=_do_load,
            on_unload=_do_unload,
        )
    except StartupError as exc:
        _fail_startup(str(exc), root, platform, instance_lock)

    # ------------------------------------------------------------------
    # Splash screen
    # ------------------------------------------------------------------
    splash = None
    if _CTK_AVAILABLE:
        from whisperkey.splash import SplashScreen

        splash = SplashScreen(master=root)
        splash.set_status("Inicializando WhisperKey...")

    # 1. Transcription worker daemon
    worker = threading.Thread(
        target=transcription_worker,
        args=(state, config, inject_text, sounds, overlay),
        daemon=True,
    )
    worker.start()

    # 2. Model loader daemon
    def _load_with_splash() -> None:
        if splash is not None:
            splash.set_status("Cargando modelo Whisper...")
        try:
            load_model(state, config, sounds, overlay, on_failure=_show_load_failure)
        except Exception as exc:
            log.exception("Error al cargar modelo Whisper: %s", exc)
        finally:
            if splash is not None:
                splash.close()

    loader = threading.Thread(
        target=_load_with_splash,
        daemon=True,
    )
    loader.start()

    # 5. Tray — daemon thread (no bloquea main thread)
    def _on_quit(icon=None) -> None:
        log.info("Iniciando shutdown...")
        state.shutdown_event.set()

        try:
            stop_stream(stream)
        except Exception as exc:
            log.warning("Error al detener stream de audio: %s", exc)

        try:
            listener.stop()
        except Exception as exc:
            log.warning("Error al detener listener de teclado: %s", exc)

        try:
            state.put_sentinel()
        except Exception:
            pass

        try:
            worker.join(timeout=5)
            if worker.is_alive():
                log.warning("transcription_worker no terminó en 5s")
        except Exception as exc:
            log.warning("Error al esperar worker: %s", exc)

        try:
            loader.join(timeout=5)
            if loader.is_alive():
                log.warning("loader no terminó en 5s")
        except Exception as exc:
            log.warning("Error al esperar loader: %s", exc)

        try:
            unload_model(state)
        except Exception as exc:
            log.warning("Error al descargar modelo: %s", exc)

        try:
            overlay.destroy()
        except Exception as exc:
            log.warning("Error al destruir overlay: %s", exc)

        if splash is not None:
            try:
                splash.close()
            except Exception:
                pass

        try:
            root.after(0, root.destroy)
        except Exception:
            pass

        if icon is not None:
            try:
                icon.stop()
            except Exception as exc:
                log.warning("Error al detener icono de bandeja: %s", exc)

        platform.release_single_instance_lock(instance_lock)

    tray_thread = threading.Thread(
        target=start_tray,
        args=(state, config),
        kwargs={
            "on_load": _do_load,
            "on_unload": _do_unload,
            "on_quit": _on_quit,
            "master": root,
        },
        daemon=True,
        name="tray",
    )
    tray_thread.start()

    # Main thread corre el loop de tkinter
    try:
        root.mainloop()
    except KeyboardInterrupt:
        _on_quit()

    log.info("WhisperKey finalizado.")



if __name__ == "__main__":
    main()
