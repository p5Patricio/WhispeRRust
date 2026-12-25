"""Captura de audio via sounddevice."""

from __future__ import annotations

import logging
import queue
import threading
import time

import sounddevice as sd

from whisperkey.errors import AudioDeviceError
from whisperkey.state import AppState

log = logging.getLogger(__name__)

# Gap between capture callbacks that means the stream stalled (sleep, device
# change) rather than merely ran late.
_STALL_SECONDS = 4.0
# Rate-limit the drop warning so a sustained overflow cannot flood the log.
_DROP_LOG_EVERY = 25
# How often the supervisor checks that the input stream is still delivering.
_MONITOR_INTERVAL_S = 2.0
# Delay before the second reopen attempt; doubles on each failure up to the cap.
_BACKOFF_BASE_S = 1.0
_BACKOFF_MAX_S = 30.0


class ManagedInputStream:
    """An input stream that is reopened when the device drops.

    The PortAudio stream is opened once and used to stay dead for the rest of
    the session when it stopped (USB mic unplugged, Bluetooth profile switch,
    sleep/resume): the app still looked ready while recording nothing. A small
    daemon supervisor now watches it and reopens it with backoff.

    It quacks like ``sounddevice.InputStream`` for the parts the application
    uses (``stop``/``close``, and attribute reads fall through to the current
    stream), so the object held by the composition root always closes whichever
    stream is current, even after a reopen.
    """

    def __init__(self, state: AppState, config: dict, overlay=None) -> None:
        audio_cfg = config["audio"]
        self._state = state
        self._overlay = overlay
        self._sample_rate: int = audio_cfg["sample_rate"]
        self._channels: int = audio_cfg["channels"]
        self._dtype: str = audio_cfg["dtype"]
        self._device_name: str = audio_cfg.get("device", "")

        self._stream = None
        # Guards publishing/reading ``_stream`` so stop() and a reopen in
        # flight cannot leave a live stream behind that nobody will close.
        self._stream_lock = threading.Lock()
        self._stop_event = threading.Event()
        self._stalled = threading.Event()
        self._monitor: threading.Thread | None = None
        # Updated by the callback on every block; plain float stores are atomic.
        self._last_beat = time.monotonic()
        self._failures = 0
        self._retry_at = 0.0

    # ------------------------------------------------------------------
    # sounddevice.InputStream look-alike
    # ------------------------------------------------------------------

    @property
    def current(self):
        """The underlying stream that is open right now."""
        return self._stream

    def __getattr__(self, name: str):
        # Only reached when normal lookup fails: delegate to the live stream.
        stream = self.__dict__.get("_stream")
        if stream is None:
            raise AttributeError(name)
        return getattr(stream, name)

    def start(self) -> None:
        """Open the stream (raising on failure) and start the supervisor."""
        self._open()
        self._monitor = threading.Thread(
            target=self._monitor_loop, daemon=True, name="whisperkey-audio-monitor"
        )
        self._monitor.start()

    def stop(self) -> None:
        """Stop the supervisor first so it cannot reopen what is being closed."""
        self._stop_event.set()
        monitor = self._monitor
        if monitor is not None and monitor is not threading.current_thread():
            monitor.join(timeout=5)
        # Any open still in flight sees the stop event under this lock and
        # discards its stream, so what is read here is the final one.
        with self._stream_lock:
            stream = self._stream
        stream.stop()

    def close(self) -> None:
        with self._stream_lock:
            stream = self._stream
        stream.close()

    # ------------------------------------------------------------------
    # Capture
    # ------------------------------------------------------------------

    def _resolve_device(self) -> int | None:
        """Find the input device index by name; None means system default."""
        if not self._device_name:
            return None
        try:
            for idx, dev in enumerate(sd.query_devices()):
                if dev["max_input_channels"] > 0 and self._device_name in dev["name"]:
                    return idx
            log.warning(
                "Dispositivo de audio '%s' no encontrado. Usando predeterminado.",
                self._device_name,
            )
        except Exception as exc:
            log.warning(
                "Error al buscar dispositivo de audio '%s': %s. Usando predeterminado.",
                self._device_name, exc,
            )
        return None

    @staticmethod
    def _refresh_devices() -> None:
        """Make PortAudio re-enumerate devices.

        PortAudio freezes its device list when it is initialised, so after a
        mic is unplugged and replugged every reopen keeps failing against the
        stale list. Terminate/initialize is the documented way to refresh it in
        python-sounddevice. It invalidates every open stream, which is safe
        here only because this module owns the sole stream and has already
        closed it before calling this.
        """
        try:
            sd._terminate()
            sd._initialize()
        except Exception as exc:
            log.warning("No se pudo refrescar la lista de dispositivos de audio: %s", exc)

    def _open(self, refresh_devices: bool = False) -> bool:
        """Open and publish a new stream; False if a stop() won the race."""
        if refresh_devices:
            self._refresh_devices()
        stream = sd.InputStream(
            device=self._resolve_device(),
            samplerate=self._sample_rate,
            channels=self._channels,
            dtype=self._dtype,
            callback=self._callback,
        )
        try:
            stream.start()
        except Exception:
            try:
                stream.close()
            except Exception:
                pass
            raise
        with self._stream_lock:
            if not self._stop_event.is_set():
                self._last_beat = time.monotonic()
                self._stream = stream
                return True
        # stop() ran while this stream was opening: nobody would ever close it.
        for method in ("stop", "close"):
            try:
                getattr(stream, method)()
            except Exception:
                pass
        return False

    def _callback(self, indata, frames, time_info, status) -> None:  # noqa: ARG002
        """PortAudio realtime callback: O(1), flags and enqueue only.

        Anything that takes locks or touches the UI (resetting the recording,
        hiding the overlay) is left to the supervisor so this never stalls the
        audio thread.
        """
        # Monotonic: a wall-clock delta moves with NTP corrections and DST, so
        # time.time() can trip this watchdog on a perfectly healthy machine.
        now = time.monotonic()
        if (now - self._last_beat) > _STALL_SECONDS:
            self._stalled.set()
        self._last_beat = now

        state = self._state
        if state.should_capture():
            try:
                state.audio_queue.put_nowait(indata.copy())
            except queue.Full:
                # Dropping audio is data loss and must never be silent: it
                # reaches the user as words spliced together mid-sentence.
                total = state.note_dropped_chunk()
                if total == 1 or total % _DROP_LOG_EVERY == 0:
                    log.warning(
                        "Cola de audio llena: %d chunks descartados. "
                        "Se está perdiendo audio de la grabación.",
                        total,
                    )

    # ------------------------------------------------------------------
    # Supervisor
    # ------------------------------------------------------------------

    def _monitor_loop(self) -> None:
        while not (self._stop_event.wait(_MONITOR_INTERVAL_S)
                   or self._state.shutdown_event.is_set()):
            try:
                self._check()
            except Exception:
                log.exception("Error en el supervisor de audio")

    def _check(self) -> None:
        """One supervisor tick: recover a stall, then reopen a dead stream."""
        if self._stalled.is_set():
            self._stalled.clear()
            log.warning("Captura de audio interrumpida. Descartando la grabación en curso.")
            self._discard_recording()

        if self._is_healthy():
            self._failures = 0
            return
        if time.monotonic() < self._retry_at:
            return
        self._reopen()

    def _is_healthy(self) -> bool:
        stream = self._stream
        try:
            if not getattr(stream, "active", True):
                return False
        except Exception:
            return False
        # A live stream calls back continuously, even while idle. Silence for
        # this long means it stopped delivering without reporting it (sleep).
        return (time.monotonic() - self._last_beat) <= _STALL_SECONDS

    def _reopen(self) -> None:
        log.warning(
            "El flujo de audio se detuvo. Reabriendo el micrófono (intento %d)...",
            self._failures + 1,
        )
        self._discard_recording()
        old = self._stream
        for method in ("stop", "close"):
            try:
                getattr(old, method)()
            except Exception:
                pass

        try:
            if not self._open(refresh_devices=True):
                return  # stopped on purpose while reopening
        except Exception as exc:
            self._failures += 1
            delay = min(_BACKOFF_MAX_S, _BACKOFF_BASE_S * 2 ** (self._failures - 1))
            self._retry_at = time.monotonic() + delay
            log.warning(
                "No se pudo reabrir el micrófono: %s. Nuevo intento en %.0fs.", exc, delay
            )
            return

        self._failures = 0
        self._retry_at = 0.0
        log.info("Micrófono reabierto.")

    def _discard_recording(self) -> None:
        """Drop the recording the broken stream was feeding."""
        self._state.reset_recording()
        if self._overlay is not None:
            self._overlay.hide()


def start_stream(state: AppState, config: dict, overlay=None) -> ManagedInputStream:
    """Crea e inicia el InputStream de PortAudio bajo supervisión.

    El callback es O(1): sólo encola si está grabando.
    Si la cola está llena descarta el chunk más viejo (drop-oldest).
    Si el dispositivo se pierde, un supervisor reabre el stream.
    """
    stream = ManagedInputStream(state, config, overlay)
    stream.start()
    return stream


def stop_stream(stream: sd.InputStream | ManagedInputStream) -> None:
    """Detiene y cierra el stream de audio."""
    try:
        stream.stop()
        stream.close()
    except Exception as exc:
        log.warning("Error al detener stream de audio: %s", exc)
        raise AudioDeviceError(f"No se pudo detener el stream de audio: {exc}") from exc
