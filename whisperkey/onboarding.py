"""Asistente de primer uso (onboarding wizard) para WhisperKey."""

from __future__ import annotations

import logging
import queue
import threading
import tkinter as tk
from dataclasses import dataclass
from pathlib import Path
from PIL import Image

try:
    import customtkinter as ctk
except ImportError:  # pragma: no cover
    ctk = None  # type: ignore[assignment]

import numpy as np
import sounddevice as sd
from pynput import keyboard as kb

from whisperkey import theme
from whisperkey import config as config_module
from whisperkey.downloads import download_summary
from whisperkey.keys import (
    captured_key_name,
    find_hotkey_conflict,
    first_key,
    friendly_key_name,
    is_valid_key,
)
from whisperkey.platform import get_platform
from whisperkey.sounds import play_ready

log = logging.getLogger(__name__)

_DEFAULT_MIC = "Predeterminado del sistema"

_STEP_TITLES = [
    "Bienvenido",
    "Hardware",
    "Micrófono",
    "Atajos de teclado",
    "Inicio automático",
    "Tutorial",
]


@dataclass(frozen=True)
class HardwareInfo:
    """What the hardware step shows, gathered off the UI thread."""

    has_nvidia_gpu: bool
    ram_gb: float | None
    model: str
    model_present: bool
    needs_gpu_engine: bool


def detect_hardware() -> HardwareInfo:
    """Probe GPU, RAM and the recommended model. SLOW: never call on the UI thread.

    ``nvidia-smi`` is queried with a 5 s timeout, twice, so on a machine with a
    stuck driver this would freeze the window for ~10 s.
    """
    platform = get_platform()
    device, _ = platform.detect_gpu()

    try:
        import psutil

        ram_gb: float | None = psutil.virtual_memory().total / (1024 ** 3)
    except Exception:
        ram_gb = None

    model = config_module.detect_optimal_model({})
    needs_gpu_engine = False
    if device == "cuda":
        try:
            from whisperkey.engine import resolve_server_exe

            needs_gpu_engine = resolve_server_exe(platform.get_cuda_bin_dir()) is None
        except Exception as exc:
            log.warning("No se pudo comprobar el motor GPU: %s", exc)
            needs_gpu_engine = True

    return HardwareInfo(
        has_nvidia_gpu=device == "cuda",
        ram_gb=ram_gb,
        model=model,
        model_present=config_module.is_model_downloaded(model),
        needs_gpu_engine=needs_gpu_engine,
    )


MIC_GOOD = "good"
MIC_QUIET = "quiet"
MIC_SILENT = "silent"

MIC_MESSAGES = {
    MIC_GOOD: "¡Perfecto! Te escuchamos bien.",
    MIC_QUIET: "Te escuchamos muy bajo. Acércate al micrófono o sube su volumen.",
    MIC_SILENT: (
        "No llegó sonido del micrófono. Revisa que esté conectado y que Windows "
        "permita usar el micrófono (Configuración > Privacidad > Micrófono)."
    ),
}
MIC_ERROR_MESSAGE = (
    "No se pudo usar el micrófono. Revisa que esté conectado y que Windows "
    "permita usar el micrófono (Configuración > Privacidad > Micrófono)."
)


def mic_verdict(rms: float, peak: float) -> str:
    """Judge a recorded test from its level, using the dictation thresholds.

    Silent: below the energy dictation itself discards as silence. Quiet: below
    what loudness normalization can lift to its target with the capped gain.
    """
    from whisperkey.transcription import (
        _MAX_GAIN,
        _SILENCE_RMS_THRESHOLD,
        _TARGET_RMS,
    )

    if peak <= 0.0 or rms < _SILENCE_RMS_THRESHOLD:
        return MIC_SILENT
    if rms < _TARGET_RMS / _MAX_GAIN:
        return MIC_QUIET
    return MIC_GOOD


def measure_level(chunks: list) -> tuple[float, float]:
    """``(rms, peak)`` of recorded audio chunks; ``(0.0, 0.0)`` when empty."""
    if not chunks:
        return 0.0, 0.0
    audio = np.concatenate([np.asarray(c, dtype=np.float32).reshape(-1) for c in chunks])
    if audio.size == 0:
        return 0.0, 0.0
    return float(np.sqrt(np.mean(np.square(audio)))), float(np.max(np.abs(audio)))


def evaluate_ptt_capture(key, toggle: str, cancel: str) -> tuple[str | None, str | None]:
    """Judge a key pressed to become the dictation key.

    Returns ``(stored_name, None)`` when it can be used, or ``(None, message)``
    with a plain explanation when not. The cancel and toggle keys are refused:
    sharing a key would make one of the two functions unreachable.
    """
    name = captured_key_name(key)
    if name is None or not is_valid_key(name):
        return None, "Esa tecla no se puede usar. Prueba con otra."
    conflict = find_hotkey_conflict(name, toggle, cancel)
    if conflict == ("ptt", "cancel"):
        return None, "Esa tecla ya sirve para cancelar el dictado. Elige otra."
    if conflict == ("ptt", "toggle"):
        return None, (
            "Esa tecla ya sirve para empezar y terminar el dictado con una "
            "pulsación. Elige otra."
        )
    return name, None


def tutorial_instructions(ptt: str, toggle: str, cancel: str = "") -> str:
    """Closing tips, naming the keys the user actually configured."""
    ptt_name = friendly_key_name(ptt)
    toggle_name = friendly_key_name(toggle)
    lines = [
        f"• Mantén presionada la tecla {ptt_name} mientras hablas y suéltala al terminar.",
        f"• También puedes pulsar {toggle_name} una vez para empezar a grabar y otra vez para terminar.",
    ]
    if cancel:
        lines.append(
            f"• Si te equivocas, pulsa {friendly_key_name(cancel)} mientras grabas "
            "para descartar el dictado."
        )
    lines += [
        "• El texto aparece solo, donde tengas el cursor.",
        "• WhisperKey vive en la bandeja del sistema, junto al reloj. En Windows 11 "
        "el ícono puede estar escondido bajo la flecha «^».",
        "• Haz clic derecho en ese ícono para abrir la Configuración o salir.",
    ]
    return "\n".join(lines)


class OnboardingWizard:
    """Wizard de 6 pasos para configurar WhisperKey en el primer uso.

    Si *customtkinter* no está disponible, escribe ``first_run = false`` y retorna.
    """

    def __init__(self, master: tk.Tk | None = None) -> None:
        self._master = master
        self._current_step = 0
        cfg = config_module.load_config()
        hotkeys = cfg.get("hotkeys", {})
        self._captured_ptt_key: str = hotkeys.get("ptt", "f9")
        self._toggle_key: str = first_key(hotkeys.get("toggle", "f10"))
        self._cancel_key: str = hotkeys.get("cancel", "esc")
        # Choices made in steps that are later destroyed: the widgets are gone
        # by the time the wizard saves, and reading them then raised TclError.
        self._selected_mic: str | None = None
        self._recording_thread: threading.Thread | None = None
        self._stop_recording = threading.Event()
        # Bumped on every visit to the hardware step so a slow probe that
        # finishes after the user moved on cannot touch destroyed widgets.
        self._hardware_visit = 0

        if ctk is None:
            log.warning("customtkinter no disponible; saltando onboarding")
            self._mark_first_run_done()
            return

        self._window = ctk.CTkToplevel(master)
        self._window.title("Bienvenido a WhisperKey")
        self._window.geometry("600x450")
        self._window.resizable(False, False)
        if master is not None:
            self._window.transient(master)
        self._window.protocol("WM_DELETE_WINDOW", self._on_close)

        # El avance va arriba del todo y a lo ancho: puesto bajo el texto se
        # leía como un subrayado suelto en vez de como progreso.
        self._progress = ctk.CTkProgressBar(
            self._window, height=3, corner_radius=0,
            fg_color=theme.BG_SURFACE, progress_color=theme.ACCENT,
        )
        self._progress.pack(fill="x", side="top")

        self._header = ctk.CTkLabel(
            self._window,
            text="",
            font=theme.font(theme.SIZE_TITLE, "bold"),
        )
        self._header.pack(pady=(theme.SPACE_LG, theme.SPACE_XS))

        self._step_label = ctk.CTkLabel(
            self._window, text="",
            font=theme.font(theme.SIZE_SMALL), text_color=theme.TEXT_MUTED,
        )
        self._step_label.pack(pady=(0, theme.SPACE_MD))

        # Pie fijo abajo: los botones estaban contra el borde de la ventana.
        self._nav = ctk.CTkFrame(self._window, fg_color="transparent")
        self._nav.pack(side="bottom", fill="x",
                       padx=theme.SPACE_LG, pady=(theme.SPACE_MD, theme.SPACE_LG))

        # El contenido vive en un panel, como en la ventana de configuración;
        # suelto sobre el fondo se veía sin terminar.
        self._content = ctk.CTkFrame(
            self._window, fg_color=theme.BG_SURFACE,
            border_width=1, border_color=theme.BORDER,
        )
        self._content.pack(padx=theme.SPACE_LG, pady=(0, 0), fill="both", expand=True)

        # Secundario sin relleno: deshabilitado, un botón pintado del color de
        # acción sigue leyéndose como clickeable.
        self._btn_prev = ctk.CTkButton(
            self._nav, text="Anterior", command=self._prev_step, width=110, height=38,
            fg_color="transparent", hover_color=theme.BG_HOVER,
            text_color=theme.TEXT_MUTED, border_width=1, border_color=theme.BORDER,
        )
        self._btn_prev.pack(side="left")

        self._btn_next = ctk.CTkButton(
            self._nav, text="Siguiente", command=self._next_step, width=170, height=38,
        )
        self._btn_next.pack(side="right")

        self._show_step(0)

    # ------------------------------------------------------------------
    # Navegación
    # ------------------------------------------------------------------

    def _show_step(self, idx: int) -> None:
        """Renderiza el paso *idx* (0-based)."""
        assert ctk is not None
        self._current_step = idx
        self._header.configure(text=_STEP_TITLES[idx])
        self._step_label.configure(text=f"Paso {idx + 1} de {len(_STEP_TITLES)}")
        self._progress.set((idx + 1) / len(_STEP_TITLES))

        self._remember_choices()
        for w in self._content.winfo_children():
            w.destroy()

        if idx == 0:
            self._build_step_welcome()
        elif idx == 1:
            self._build_step_hardware()
        elif idx == 2:
            self._build_step_mic()
        elif idx == 3:
            self._build_step_hotkeys()
        elif idx == 4:
            self._build_step_autostart()
        elif idx == 5:
            self._build_step_tutorial()

        # En el primer paso el botón desaparece en vez de quedar deshabilitado:
        # un control apagado sigue pidiendo atención sin poder darle nada.
        if idx == 0:
            self._btn_prev.pack_forget()
        else:
            self._btn_prev.pack(side="left")
        if idx == len(_STEP_TITLES) - 1:
            self._btn_next.configure(text="Empezar a usar WhisperKey")
        else:
            self._btn_next.configure(text="Siguiente")

    def _next_step(self) -> None:
        if self._current_step == len(_STEP_TITLES) - 1:
            self._apply_autostart()
            self._mark_first_run_done()
            self._window.destroy()
        else:
            self._show_step(self._current_step + 1)

    def _prev_step(self) -> None:
        if self._current_step > 0:
            self._show_step(self._current_step - 1)

    def _on_close(self) -> None:
        self._mark_first_run_done()
        self._window.destroy()

    def _remember_choices(self) -> None:
        """Keep the microphone choice before its widget is destroyed."""
        combo = getattr(self, "_mic_combo", None)
        if combo is None:
            return
        try:
            self._selected_mic = combo.get()
        except tk.TclError:
            pass  # already destroyed: the remembered value stays

    def _mark_first_run_done(self) -> None:
        """Escribe ``first_run = false`` en config.toml."""
        self._remember_choices()
        config_path = Path(config_module.get_config_path())
        try:
            if config_path.exists():
                import tomllib
                with open(config_path, "rb") as f:
                    cfg = tomllib.load(f)
            else:
                cfg = {}
            if "app" not in cfg:
                cfg["app"] = {}
            cfg["app"]["first_run"] = False

            if "hotkeys" not in cfg:
                cfg["hotkeys"] = {}
            cfg["hotkeys"]["ptt"] = self._captured_ptt_key

            if "audio" not in cfg:
                cfg["audio"] = {}
            selected_val = getattr(self, "_selected_mic", None)
            if selected_val is not None:
                cfg["audio"]["device"] = "" if selected_val == _DEFAULT_MIC else selected_val

            sounds_var = getattr(self, "_sounds_var", None)
            if sounds_var is not None:
                cfg["audio"]["notification_sounds"] = sounds_var.get()

            config_module.write_config(str(config_path), cfg)
        except Exception as exc:
            log.warning("No se pudo marcar first_run como false: %s", exc)

    # ------------------------------------------------------------------
    # Step 1 — Welcome
    # ------------------------------------------------------------------

    def _build_step_welcome(self) -> None:
        assert ctk is not None
        import os
        logo_path = os.path.join(os.path.dirname(os.path.dirname(__file__)), "assets", "logo.png")
        if os.path.exists(logo_path):
            try:
                pil_image = Image.open(logo_path)
                # Mantener aspect ratio: logo original es 1148x730 (~1.57:1)
                max_width = 100
                aspect_ratio = pil_image.width / pil_image.height
                logo_height = int(max_width / aspect_ratio)
                logo_image = ctk.CTkImage(
                    light_image=pil_image,
                    dark_image=pil_image,
                    size=(max_width, logo_height)
                )
                ctk.CTkLabel(self._content, text="", image=logo_image).pack(pady=(10, 0))
            except Exception as e:
                log.warning("No se pudo cargar el logo en onboarding: %s", e)

        ctk.CTkLabel(
            self._content,
            text="Bienvenido a WhisperKey",
            font=ctk.CTkFont(size=20, weight="bold"),
        ).pack(pady=20)
        ctk.CTkLabel(
            self._content,
            text="Dictado por voz local, sin nube, bilingüe español/inglés.\n"
                 "Te guiaremos en unos pasos rápidos para configurar todo.",
            font=ctk.CTkFont(size=13),
            justify="center",
        ).pack(pady=10)

    # ------------------------------------------------------------------
    # Step 2 — Hardware
    # ------------------------------------------------------------------

    def _build_step_hardware(self) -> None:
        assert ctk is not None
        self._hardware_visit += 1
        visit = self._hardware_visit

        ctk.CTkLabel(self._content, text="Tu equipo", font=ctk.CTkFont(size=16, weight="bold")).pack(pady=10)
        self._hw_gpu = ctk.CTkLabel(self._content, text="Placa de video: detectando...", font=ctk.CTkFont(size=13))
        self._hw_gpu.pack(pady=5)
        self._hw_ram = ctk.CTkLabel(self._content, text="Memoria (RAM): detectando...", font=ctk.CTkFont(size=13))
        self._hw_ram.pack(pady=5)
        self._hw_model = ctk.CTkLabel(
            self._content,
            text="Modelo de voz recomendado: detectando...",
            font=ctk.CTkFont(size=13, weight="bold"),
            text_color=theme.ACCENT_SOFT,
        )
        self._hw_model.pack(pady=(15, 5))
        self._hw_download = ctk.CTkLabel(
            self._content, text="", font=ctk.CTkFont(size=13),
            wraplength=480, justify="center",
        )
        self._hw_download.pack(pady=10, padx=theme.SPACE_LG)

        threading.Thread(
            target=self._probe_hardware, args=(visit,), daemon=True, name="onboarding-hw"
        ).start()

    def _probe_hardware(self, visit: int) -> None:
        """Worker thread: probe, then hand the result to the Tk thread."""
        try:
            info = detect_hardware()
        except Exception as exc:
            log.warning("No se pudo detectar el hardware: %s", exc)
            info = None
        window = getattr(self, "_window", None)
        if window is not None:
            try:
                window.after(0, lambda: self._apply_hardware(visit, info))
            except Exception:
                pass  # the window was closed while probing

    def _apply_hardware(self, visit: int, info: HardwareInfo | None) -> None:
        """Fill the hardware step. Tk thread only; ignores a stale probe."""
        if visit != self._hardware_visit or self._current_step != 1:
            return
        try:
            if info is None:
                self._hw_gpu.configure(text="Placa de video: no se pudo detectar")
                self._hw_ram.configure(text="Memoria (RAM): no se pudo detectar")
                self._hw_model.configure(text="")
                return
            self._hw_gpu.configure(
                text="Placa de video: NVIDIA" if info.has_nvidia_gpu
                else "Placa de video: no NVIDIA (se usará el procesador)"
            )
            self._hw_ram.configure(
                text=f"Memoria (RAM): {info.ram_gb:.1f} GB" if info.ram_gb is not None
                else "Memoria (RAM): no detectada"
            )
            self._hw_model.configure(text=f"Modelo de voz recomendado: {info.model}")
            self._hw_download.configure(
                text=download_summary(
                    info.model,
                    model_present=info.model_present,
                    needs_gpu_engine=info.needs_gpu_engine,
                )
            )
        except tk.TclError:
            pass  # the step was torn down meanwhile

    # ------------------------------------------------------------------
    # Step 3 — Mic Test
    # ------------------------------------------------------------------

    def _build_step_mic(self) -> None:
        assert ctk is not None
        self._mic_status = ctk.CTkLabel(self._content, text="Presiona el botón y di una frase para probar tu micrófono", font=ctk.CTkFont(size=13), wraplength=520, justify="center")
        self._mic_status.pack(pady=10)

        # Selector de micrófono
        try:
            import sounddevice as sd
            devices = sd.query_devices()
            input_devices = [_DEFAULT_MIC]
            for dev in devices:
                if dev["max_input_channels"] > 0:
                    name = dev["name"]
                    if name not in input_devices:
                        input_devices.append(name)
        except Exception:
            input_devices = [_DEFAULT_MIC]

        ctk.CTkLabel(self._content, text="Elige tu micrófono:", font=ctk.CTkFont(size=12)).pack(pady=(10, 2))
        self._mic_combo = ctk.CTkComboBox(self._content, values=input_devices, width=320)
        remembered = self._selected_mic
        self._mic_combo.set(remembered if remembered in input_devices else _DEFAULT_MIC)
        self._mic_combo.pack(pady=2)

        self._volume_bar = ctk.CTkProgressBar(self._content, width=300)
        self._volume_bar.set(0)
        self._volume_bar.pack(pady=15)

        self._mic_btn = ctk.CTkButton(self._content, text="Probar micrófono (3s)", command=self._start_mic_test)
        self._mic_btn.pack(pady=10)

    def _start_mic_test(self) -> None:
        if self._recording_thread is not None and self._recording_thread.is_alive():
            return
        self._stop_recording.clear()
        self._mic_btn.configure(state="disabled")
        self._mic_status.configure(text="Grabando... habla con normalidad")
        self._recording_thread = threading.Thread(target=self._record_3s, daemon=True)
        self._recording_thread.start()

    def _record_3s(self) -> None:
        """Graba 3 segundos, actualiza la barra de volumen y mide el nivel."""
        try:
            duration = 3.0
            samplerate = 16000
            channels = 1
            q: queue.Queue = queue.Queue()
            recorded: list = []

            def callback(indata, frames, time_info, status):  # noqa: ARG001
                if not self._stop_recording.is_set():
                    q.put(indata.copy())

            # Resolver dispositivo seleccionado
            selected_mic = self._mic_combo.get()
            device_id = None
            if selected_mic != _DEFAULT_MIC:
                try:
                    devices = sd.query_devices()
                    for idx, dev in enumerate(devices):
                        if dev["max_input_channels"] > 0 and selected_mic in dev["name"]:
                            device_id = idx
                            break
                except Exception:
                    pass

            with sd.InputStream(device=device_id, samplerate=samplerate, channels=channels, callback=callback):
                import time
                start = time.time()
                while time.time() - start < duration and not self._stop_recording.is_set():
                    try:
                        data = q.get(timeout=0.1)
                        recorded.append(data)
                        peak = float(np.max(np.abs(data)))
                        if self._window is not None:
                            self._window.after(0, lambda v=peak: self._volume_bar.set(min(v, 1.0)))
                    except queue.Empty:
                        continue

            if not self._stop_recording.is_set():
                rms, peak = measure_level(recorded)
                verdict = mic_verdict(rms, peak)
                log.info("Prueba de micrófono: rms=%.5f pico=%.3f -> %s", rms, peak, verdict)
                self._window.after(0, lambda v=verdict: self._mic_test_done(v))
        except Exception as exc:
            log.warning("Error en test de micrófono: %s", exc)
            if self._window is not None:
                self._window.after(0, lambda: self._mic_status.configure(text=MIC_ERROR_MESSAGE))
                self._window.after(0, lambda: self._mic_btn.configure(state="normal"))

    def _mic_test_done(self, verdict: str = MIC_GOOD) -> None:
        self._mic_status.configure(text=MIC_MESSAGES[verdict])
        self._mic_btn.configure(state="normal")
        self._volume_bar.set(0)
        if verdict == MIC_GOOD:
            play_ready()

    # ------------------------------------------------------------------
    # Step 4 — Hotkeys
    # ------------------------------------------------------------------

    def _build_step_hotkeys(self) -> None:
        assert ctk is not None
        ctk.CTkLabel(
            self._content,
            text="Elige la tecla para hablar",
            font=ctk.CTkFont(size=13),
        ).pack(pady=(10, 2))
        ctk.CTkLabel(
            self._content,
            text="Mantenla presionada mientras hablas y suéltala para que se escriba el texto.",
            font=theme.font(theme.SIZE_SMALL), text_color=theme.TEXT_MUTED,
            wraplength=500, justify="center",
        ).pack()

        self._hotkey_label = ctk.CTkLabel(
            self._content,
            text=f"Tecla actual: {friendly_key_name(self._captured_ptt_key)}",
            wraplength=500,
            font=ctk.CTkFont(size=16, weight="bold"),
            text_color=theme.ACCENT_SOFT,
        )
        self._hotkey_label.pack(pady=15)

        self._capture_btn = ctk.CTkButton(self._content, text="Presiona aquí para cambiar la tecla", command=self._capture_ptt)
        self._capture_btn.pack(pady=10)

    def _capture_ptt(self) -> None:
        self._hotkey_label.configure(text="Presiona la nueva tecla en tu teclado...")
        self._capture_btn.configure(state="disabled")

        listener: kb.Listener | None = None

        def on_press(key) -> None:
            nonlocal listener
            # Runs on the pynput thread: decide here, touch Tk via after().
            key_str, error = evaluate_ptt_capture(key, self._toggle_key, self._cancel_key)
            if self._window is not None:
                self._window.after(0, lambda k=key_str, e=error: self._apply_capture(k, e))
            if listener is not None:
                listener.stop()

        listener = kb.Listener(on_press=on_press)
        listener.start()

    def _apply_capture(self, key_str: str | None, error: str | None) -> None:
        """Show the outcome of a key capture. Tk thread only."""
        try:
            if key_str is not None:
                self._captured_ptt_key = key_str
                self._hotkey_label.configure(
                    text=f"Tecla elegida: {friendly_key_name(key_str)}"
                )
            else:
                # The previous key stays: say so, instead of silently
                # replacing it with a default.
                self._hotkey_label.configure(
                    text=f"{error}\nSigue activa: {friendly_key_name(self._captured_ptt_key)}"
                )
            self._capture_btn.configure(state="normal")
        except tk.TclError:
            pass  # the step was torn down meanwhile

    # ------------------------------------------------------------------
    # Step 5 — Autostart
    # ------------------------------------------------------------------

    def _build_step_autostart(self) -> None:
        assert ctk is not None
        ctk.CTkLabel(
            self._content,
            text="Preferencias de la aplicación",
            font=ctk.CTkFont(size=16, weight="bold"),
        ).pack(pady=5)

        ctk.CTkLabel(
            self._content,
            text="Elige cómo quieres que funcione WhisperKey.",
            font=ctk.CTkFont(size=13),
            justify="center",
        ).pack(pady=5)

        # Reuse the variables so going back and forth keeps the user's choice.
        if getattr(self, "_autostart_var", None) is None:
            self._autostart_var = tk.BooleanVar(value=True)
        ctk.CTkCheckBox(
            self._content,
            text="Iniciar WhisperKey automáticamente al encender el equipo",
            variable=self._autostart_var,
            onvalue=True,
            offvalue=False,
        ).pack(pady=10)

        if getattr(self, "_sounds_var", None) is None:
            self._sounds_var = tk.BooleanVar(value=True)
        ctk.CTkCheckBox(
            self._content,
            text="Habilitar sonidos de notificación",
            variable=self._sounds_var,
            onvalue=True,
            offvalue=False,
        ).pack(pady=10)

    def _apply_autostart(self) -> None:
        """Aplica la preferencia de inicio automático si el usuario la seleccionó."""
        if getattr(self, "_autostart_var", None) is not None and self._autostart_var.get():
            try:
                platform = get_platform()
                platform.setup_autostart()
            except Exception as exc:
                log.warning("No se pudo configurar inicio automático: %s", exc)

    # ------------------------------------------------------------------
    # Step 6 — Tutorial
    # ------------------------------------------------------------------

    def _build_step_tutorial(self) -> None:
        assert ctk is not None
        ctk.CTkLabel(
            self._content,
            text="¡Listo para usar WhisperKey!",
            font=ctk.CTkFont(size=16, weight="bold"),
        ).pack(pady=10)

        instructions = tutorial_instructions(
            self._captured_ptt_key, self._toggle_key, self._cancel_key
        )
        ctk.CTkLabel(
            self._content,
            text=instructions,
            font=ctk.CTkFont(size=13),
            justify="left",
            wraplength=520,
        ).pack(pady=10, padx=theme.SPACE_LG)
