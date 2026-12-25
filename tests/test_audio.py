"""Rigorous tests for audio stream capture via mocked sounddevice."""

from __future__ import annotations

import threading
import time
from typing import Any, Callable
from unittest.mock import MagicMock

import numpy as np
import pytest

from whisperkey import audio
from whisperkey.state import AppState


class FakeInputStream:
    """Mock sounddevice.InputStream that invokes the callback when started."""

    def __init__(
        self,
        callback: Callable[..., None],
        device: int | None = None,
        samplerate: int = 16000,
        channels: int = 1,
        dtype: str = "float32",
        **kwargs: Any,
    ) -> None:
        self.callback = callback
        self.device = device
        self.samplerate = samplerate
        self.channels = channels
        self.dtype = dtype
        self._started = False
        self._closed = False

    def start(self) -> None:
        self._started = True

    def stop(self) -> None:
        self._started = False

    def close(self) -> None:
        self._closed = True

    @property
    def active(self) -> bool:
        return self._started

    def inject(self, frames: int = 1024) -> None:
        if not self._started:
            return
        data = np.zeros((frames, self.channels), dtype=self.dtype)
        self.callback(data, frames, None, None)


@pytest.fixture
def portaudio_calls() -> list[str]:
    """Ordered log of stream opens and PortAudio terminate/initialize calls."""
    return []


@pytest.fixture
def mock_sounddevice(monkeypatch: pytest.MonkeyPatch, portaudio_calls: list[str]):
    """Replace sounddevice with a factory that captures InputStream instances."""
    streams: list[FakeInputStream] = []

    def fake_input_stream(*args: Any, **kwargs: Any) -> FakeInputStream:
        stream = FakeInputStream(*args, **kwargs)
        streams.append(stream)
        portaudio_calls.append("open")
        return stream

    monkeypatch.setattr("sounddevice.InputStream", fake_input_stream)
    monkeypatch.setattr("sounddevice.query_devices", lambda: [
        {"name": "Mic 1", "max_input_channels": 2},
        {"name": "Mic 2", "max_input_channels": 2},
    ])

    # Reopens refresh PortAudio's device list; never reach the real library.
    monkeypatch.setattr("sounddevice._terminate", lambda: portaudio_calls.append("terminate"))
    monkeypatch.setattr("sounddevice._initialize", lambda: portaudio_calls.append("initialize"))

    # Every start_stream spawns a supervisor; stop them all at teardown so none
    # outlives the patched sounddevice and reaches for the real microphone.
    managed: list[audio.ManagedInputStream] = []
    real_start_stream = audio.start_stream

    def tracking_start_stream(*args: Any, **kwargs: Any) -> audio.ManagedInputStream:
        stream = real_start_stream(*args, **kwargs)
        managed.append(stream)
        return stream

    monkeypatch.setattr(audio, "start_stream", tracking_start_stream)
    yield streams
    for stream in managed:
        stream._stop_event.set()


class TestStartStream:
    def test_start_stream_creates_input_stream(self, mock_sounddevice: list) -> None:
        state = AppState(audio_queue_maxsize=10)
        config = {"audio": {"sample_rate": 16000, "channels": 1, "dtype": "float32", "device": ""}}
        stream = audio.start_stream(state, config)
        assert stream._started is True
        assert stream.samplerate == 16000
        assert stream.channels == 1
        assert stream.dtype == "float32"

    def test_callback_enqueues_when_recording(self, mock_sounddevice: list) -> None:
        state = AppState(audio_queue_maxsize=10)
        config = {"audio": {"sample_rate": 16000, "channels": 1, "dtype": "float32", "device": ""}}
        stream = audio.start_stream(state, config)
        state.set_ptt(True)
        stream.inject(frames=512)
        assert state.audio_queue.qsize() == 1

    def test_callback_ignores_when_not_recording(self, mock_sounddevice: list) -> None:
        state = AppState(audio_queue_maxsize=10)
        config = {"audio": {"sample_rate": 16000, "channels": 1, "dtype": "float32", "device": ""}}
        stream = audio.start_stream(state, config)
        stream.inject(frames=512)
        assert state.audio_queue.empty()

    def test_callback_resolves_device_by_name(self, mock_sounddevice: list) -> None:
        state = AppState(audio_queue_maxsize=10)
        config = {"audio": {"sample_rate": 16000, "channels": 1, "dtype": "float32", "device": "Mic 2"}}
        audio.start_stream(state, config)
        assert mock_sounddevice[0].device == 1

    def test_callback_falls_back_to_default_when_device_not_found(self, mock_sounddevice: list) -> None:
        state = AppState(audio_queue_maxsize=10)
        config = {"audio": {"sample_rate": 16000, "channels": 1, "dtype": "float32", "device": "Unknown Mic"}}
        audio.start_stream(state, config)
        assert mock_sounddevice[0].device is None

    def test_callback_drops_oldest_when_queue_full(self, mock_sounddevice: list) -> None:
        state = AppState(audio_queue_maxsize=2)
        config = {"audio": {"sample_rate": 16000, "channels": 1, "dtype": "float32", "device": ""}}
        stream = audio.start_stream(state, config)
        state.set_ptt(True)
        stream.inject(frames=512)
        stream.inject(frames=512)
        stream.inject(frames=512)
        assert state.audio_queue.qsize() == 2
        first = state.audio_queue.get_nowait()
        second = state.audio_queue.get_nowait()
        assert first.shape[0] == 512
        assert second.shape[0] == 512

    def test_callback_only_flags_a_stall(
        self, mock_sounddevice: list, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        """The realtime callback must not reset state or touch the overlay."""
        monkeypatch.setattr(audio, "_STALL_SECONDS", 0.05)
        state = AppState(audio_queue_maxsize=10)
        overlay = MagicMock()
        config = {"audio": {"sample_rate": 16000, "channels": 1, "dtype": "float32", "device": ""}}
        stream = audio.start_stream(state, config, overlay=overlay)
        state.set_ptt(True)
        stream.inject(frames=512)
        time.sleep(0.1)
        stream.inject(frames=512)  # first block after the gap
        assert state.get_ptt() is True
        overlay.hide.assert_not_called()

    def test_supervisor_discards_the_recording_after_a_stall(
        self, mock_sounddevice: list, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        monkeypatch.setattr(audio, "_STALL_SECONDS", 0.05)
        state = AppState(audio_queue_maxsize=10)
        overlay = MagicMock()
        config = {"audio": {"sample_rate": 16000, "channels": 1, "dtype": "float32", "device": ""}}
        stream = audio.start_stream(state, config, overlay=overlay)
        state.set_ptt(True)
        stream.inject(frames=512)
        time.sleep(0.1)
        stream.inject(frames=512)

        stream._check()  # one supervisor tick

        assert state.get_ptt() is False
        overlay.hide.assert_called_once()


class TestSupervisor:
    """A dropped device used to leave the app 'ready' but recording nothing."""

    @pytest.fixture(autouse=True)
    def fast_supervisor(self, monkeypatch: pytest.MonkeyPatch) -> None:
        monkeypatch.setattr(audio, "_MONITOR_INTERVAL_S", 0.01)
        monkeypatch.setattr(audio, "_BACKOFF_BASE_S", 0.01)

    @staticmethod
    def _config() -> dict:
        return {"audio": {"sample_rate": 16000, "channels": 1, "dtype": "float32", "device": ""}}

    @staticmethod
    def _wait_until(predicate: Callable[[], bool], timeout: float = 3.0) -> bool:
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            if predicate():
                return True
            time.sleep(0.005)
        return predicate()

    def test_reopens_after_the_stream_becomes_inactive(self, mock_sounddevice: list) -> None:
        state = AppState(audio_queue_maxsize=10)
        stream = audio.start_stream(state, self._config())
        first = mock_sounddevice[0]

        first._started = False  # device unplugged: PortAudio reports inactive

        assert self._wait_until(lambda: len(mock_sounddevice) == 2)
        assert mock_sounddevice[1]._started is True
        assert first._closed is True
        # The holder now exposes the new stream, so quit closes the live one.
        assert stream.current is mock_sounddevice[1]
        # And the new stream feeds the same queue.
        state.set_ptt(True)
        mock_sounddevice[1].inject(frames=512)
        assert state.audio_queue.qsize() >= 1

    def test_retries_with_backoff_until_the_device_returns(
        self, mock_sounddevice: list, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        state = AppState(audio_queue_maxsize=10)
        audio.start_stream(state, self._config())
        attempts: list[float] = []
        healthy = {"value": False}
        real_factory = audio.sd.InputStream

        def flaky(*args: Any, **kwargs: Any):
            attempts.append(time.monotonic())
            if not healthy["value"] and len(attempts) < 3:
                raise OSError("device unavailable")
            healthy["value"] = True
            return real_factory(*args, **kwargs)

        monkeypatch.setattr("sounddevice.InputStream", flaky)
        mock_sounddevice[0]._started = False

        assert self._wait_until(lambda: len(mock_sounddevice) == 2)
        assert len(attempts) == 3

    def test_reopen_refreshes_portaudio_before_opening(
        self, mock_sounddevice: list, portaudio_calls: list[str]
    ) -> None:
        state = AppState(audio_queue_maxsize=10)
        audio.start_stream(state, self._config())
        assert portaudio_calls == ["open"]  # first open never refreshes

        mock_sounddevice[0]._started = False

        assert self._wait_until(lambda: len(mock_sounddevice) == 2)
        assert portaudio_calls == ["open", "terminate", "initialize", "open"]
        # The dead stream is closed before PortAudio is torn down.
        assert mock_sounddevice[0]._closed is True

    def test_reopen_survives_a_failing_portaudio_refresh(
        self, mock_sounddevice: list, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        state = AppState(audio_queue_maxsize=10)
        audio.start_stream(state, self._config())

        def boom() -> None:
            raise RuntimeError("portaudio unavailable")

        monkeypatch.setattr("sounddevice._terminate", boom)
        mock_sounddevice[0]._started = False

        assert self._wait_until(lambda: len(mock_sounddevice) == 2)

    def test_stop_during_a_slow_open_closes_the_new_stream(
        self, mock_sounddevice: list, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        state = AppState(audio_queue_maxsize=10)
        stream = audio.ManagedInputStream(state, self._config())
        stream._open()  # initial stream, as start() would
        real_factory = audio.sd.InputStream
        opening = threading.Event()
        release = threading.Event()

        def slow_factory(*args: Any, **kwargs: Any):
            new = real_factory(*args, **kwargs)
            opening.set()
            release.wait(timeout=5)
            return new

        monkeypatch.setattr("sounddevice.InputStream", slow_factory)
        first = mock_sounddevice[0]
        result: list[bool] = []
        opener = threading.Thread(target=lambda: result.append(stream._open()))
        opener.start()
        assert opening.wait(timeout=5)

        stream._stop_event.set()  # stop() lands while the open is in flight
        release.set()
        opener.join(timeout=5)

        assert result == [False]
        leaked = mock_sounddevice[1]
        assert leaked._closed is True and leaked._started is False
        assert stream.current is first  # the discarded stream was never published

    def test_stop_ends_the_supervisor(self, mock_sounddevice: list) -> None:
        state = AppState(audio_queue_maxsize=10)
        stream = audio.start_stream(state, self._config())
        monitor = stream._monitor
        assert monitor is not None and monitor.is_alive()

        audio.stop_stream(stream)

        assert not monitor.is_alive()
        assert mock_sounddevice[0]._closed is True
        # A stream stopped on purpose must not be resurrected.
        time.sleep(0.05)
        assert len(mock_sounddevice) == 1

    def test_shutdown_event_ends_the_supervisor(self, mock_sounddevice: list) -> None:
        state = AppState(audio_queue_maxsize=10)
        stream = audio.start_stream(state, self._config())
        monitor = stream._monitor

        state.shutdown_event.set()

        assert self._wait_until(lambda: not monitor.is_alive())

    def test_quit_closes_the_reopened_stream(self, mock_sounddevice: list) -> None:
        state = AppState(audio_queue_maxsize=10)
        stream = audio.start_stream(state, self._config())
        mock_sounddevice[0]._started = False
        assert self._wait_until(lambda: len(mock_sounddevice) == 2)

        audio.stop_stream(stream)

        assert mock_sounddevice[1]._closed is True
        assert mock_sounddevice[1]._started is False


class TestStopStream:
    def test_stop_stream_stops_and_closes(self, mock_sounddevice: list) -> None:
        state = AppState(audio_queue_maxsize=10)
        config = {"audio": {"sample_rate": 16000, "channels": 1, "dtype": "float32", "device": ""}}
        stream = audio.start_stream(state, config)
        audio.stop_stream(stream)
        assert stream._started is False
        assert stream._closed is True

    def test_stop_stream_raises_audio_device_error(self, mock_sounddevice: list, monkeypatch: pytest.MonkeyPatch) -> None:
        from whisperkey.errors import AudioDeviceError
        state = AppState(audio_queue_maxsize=10)
        config = {"audio": {"sample_rate": 16000, "channels": 1, "dtype": "float32", "device": ""}}
        stream = audio.start_stream(state, config)
        stream.close = MagicMock(side_effect=RuntimeError("boom"))
        with pytest.raises(AudioDeviceError):
            audio.stop_stream(stream)
