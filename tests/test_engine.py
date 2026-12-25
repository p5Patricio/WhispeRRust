"""Regression tests for the whisper.cpp engine contract.

These cover the failure modes that made v1.2.0 lose transcription accuracy:
a binary that could not be found inside the release zip's nested layout, and a
stale binary that silently discarded every request parameter.
"""

from __future__ import annotations

import sys
import threading
import wave
from pathlib import Path
from unittest.mock import MagicMock

import pytest
import requests

from whisperkey import engine as engine_mod
from whisperkey.engine import (
    EngineCapabilities,
    WhisperServer,
    default_engine_threads,
    resolve_server_exe,
)

SERVER_NAME = "whisper-server.exe" if sys.platform == "win32" else "whisper-server"
LEGACY_NAME = "server.exe" if sys.platform == "win32" else "server"


def _touch(path: Path) -> Path:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(b"")
    return path


class TestResolveServerExe:
    def test_finds_flat_layout(self, tmp_path: Path) -> None:
        expected = _touch(tmp_path / SERVER_NAME)
        assert resolve_server_exe(tmp_path) == expected

    def test_finds_nested_release_layout(self, tmp_path: Path) -> None:
        """The CUDA release zip extracts into a Release/ subdirectory.

        Missing this is what made the app re-download 670 MB on every launch.
        """
        expected = _touch(tmp_path / "Release" / SERVER_NAME)
        assert resolve_server_exe(tmp_path) == expected

    def test_finds_nested_bin_layout(self, tmp_path: Path) -> None:
        expected = _touch(tmp_path / "bin" / SERVER_NAME)
        assert resolve_server_exe(tmp_path) == expected

    def test_falls_back_to_legacy_name(self, tmp_path: Path) -> None:
        expected = _touch(tmp_path / LEGACY_NAME)
        assert resolve_server_exe(tmp_path) == expected

    def test_prefers_modern_name_over_legacy(self, tmp_path: Path) -> None:
        modern = _touch(tmp_path / SERVER_NAME)
        _touch(tmp_path / LEGACY_NAME)
        assert resolve_server_exe(tmp_path) == modern

    def test_returns_none_when_absent(self, tmp_path: Path) -> None:
        assert resolve_server_exe(tmp_path) is None


class TestEngineCapabilities:
    def test_unknown_accepts_nothing(self) -> None:
        caps = EngineCapabilities.unknown()
        assert caps.accepts_request_params is False
        assert caps.supports_field("prompt") is False
        assert caps.supports_flag("vad") is False

    def test_binary_without_param_table_reports_no_request_fields(
        self, tmp_path: Path
    ) -> None:
        """Old builds parse no form fields at all, even ones they name."""
        exe = tmp_path / "old-server.bin"
        exe.write_bytes(b"\x00prompt\x00\x00language\x00")
        assert EngineCapabilities.probe(exe).request_fields == frozenset()

    def test_binary_with_param_table_reports_its_fields(self, tmp_path: Path) -> None:
        exe = tmp_path / "new-server.bin"
        exe.write_bytes(
            b"\x00response_format\x00\x00prompt\x00\x00beam_size\x00\x00vad\x00"
        )
        caps = EngineCapabilities.probe(exe)
        assert caps.accepts_request_params is True
        assert caps.supports_field("prompt")
        assert caps.supports_field("beam_size")
        assert not caps.supports_field("temperature_inc")

    def test_probe_of_missing_file_is_not_fatal(self, tmp_path: Path) -> None:
        caps = EngineCapabilities.probe(tmp_path / "nope.exe")
        assert caps.accepts_request_params is False


class TestRequestPayload:
    def _server(self, caps: EngineCapabilities, **kwargs) -> WhisperServer:
        server = WhisperServer(Path("engine.exe"), Path("model.bin"), **kwargs)
        server.capabilities = caps
        return server

    def test_sends_nothing_the_engine_cannot_parse(self) -> None:
        """A field the build ignores must not be sent: it looks like it worked."""
        server = self._server(EngineCapabilities.unknown(), prompt="spanglish")
        assert server._build_request_data("spanglish", "es") == {}

    def test_sends_supported_fields(self) -> None:
        caps = EngineCapabilities(
            flags=frozenset(),
            request_fields=frozenset(
                {"response_format", "temperature", "prompt", "language", "beam_size"}
            ),
        )
        server = self._server(caps, beam_size=5)
        data = server._build_request_data("spanglish", "es")
        assert data["prompt"] == "spanglish"
        assert data["language"] == "es"
        assert data["beam_size"] == "5"
        assert data["response_format"] == "json"
        assert "suppress_nst" not in data

    def test_auto_language_is_not_forced(self) -> None:
        caps = EngineCapabilities(flags=frozenset(), request_fields=frozenset({"language"}))
        server = self._server(caps, language="auto")
        assert "language" not in server._build_request_data("", None)


class TestStartupFlags:
    def test_prompt_passed_as_flag_for_old_engines(self) -> None:
        """The startup flag is the only path left when requests are ignored."""
        caps = EngineCapabilities(flags=frozenset({"prompt", "beam-size"}), request_fields=frozenset())
        server = WhisperServer(Path("e.exe"), Path("m.bin"), prompt="spanglish", beam_size=5)
        server.capabilities = caps
        flags = server._startup_decoding_flags()
        assert flags[:2] == ["--prompt", "spanglish"]
        assert "-bs" in flags

    def test_unsupported_flags_are_omitted(self) -> None:
        server = WhisperServer(Path("e.exe"), Path("m.bin"), prompt="x", beam_size=5)
        server.capabilities = EngineCapabilities.unknown()
        assert server._startup_decoding_flags() == []

    def test_vad_requires_flag_and_model_file(self, tmp_path: Path) -> None:
        vad_model = _touch(tmp_path / "silero.bin")
        caps = EngineCapabilities(
            flags=frozenset({"vad", "vad-model"}), request_fields=frozenset()
        )
        server = WhisperServer(
            Path("e.exe"), Path("m.bin"), beam_size=1, suppress_nst=False,
            vad_model_path=vad_model,
        )
        server.capabilities = caps
        assert server._startup_decoding_flags() == ["--vad", "-vm", str(vad_model)]

    def test_vad_skipped_when_model_missing(self, tmp_path: Path) -> None:
        caps = EngineCapabilities(
            flags=frozenset({"vad", "vad-model"}), request_fields=frozenset()
        )
        server = WhisperServer(
            Path("e.exe"), Path("m.bin"), beam_size=1, suppress_nst=False,
            vad_model_path=tmp_path / "absent.bin",
        )
        server.capabilities = caps
        assert server._startup_decoding_flags() == []


class TestEngineThreads:
    def test_leaves_headroom_for_the_audio_callback(self) -> None:
        import os

        cpus = os.cpu_count() or 4
        threads = default_engine_threads()
        assert threads >= 1
        assert threads <= max(1, cpus - 2)

    def test_never_returns_zero(self, monkeypatch: pytest.MonkeyPatch) -> None:
        monkeypatch.setattr("os.cpu_count", lambda: 1)
        assert default_engine_threads() == 1


# ----------------------------------------------------------------------
# Hang recovery and shutdown semantics
# ----------------------------------------------------------------------


class FakeProc:
    """Stand-in for subprocess.Popen: alive until terminated."""

    def __init__(self) -> None:
        self.terminated = False

    def poll(self):
        return 0 if self.terminated else None

    def terminate(self) -> None:
        self.terminated = True

    def kill(self) -> None:
        self.terminated = True

    def wait(self, timeout=None):
        return 0


class FakeSession:
    """Scripted requests.Session: ``post_outcomes`` items are raised or returned."""

    def __init__(self, post_outcomes=None) -> None:
        self.trust_env = False
        self.post_outcomes = list(post_outcomes or [])
        self.post_calls: list[dict] = []
        self.get_hook = None

    def get(self, url, **kwargs):
        if self.get_hook is not None:
            self.get_hook()
        return MagicMock(status_code=200)

    def post(self, url, **kwargs):
        self.post_calls.append({"url": url, **kwargs})
        outcome = self.post_outcomes.pop(0)
        if isinstance(outcome, BaseException):
            raise outcome
        if callable(outcome) and not isinstance(outcome, MagicMock):
            return outcome()
        return outcome


def _ok_response(text: str = "hola") -> MagicMock:
    resp = MagicMock()
    resp.json.return_value = {"text": text}
    return resp


def _write_wav(path: Path, seconds: float, rate: int = 16000) -> Path:
    with wave.open(str(path), "wb") as wav:
        wav.setnchannels(1)
        wav.setsampwidth(2)
        wav.setframerate(rate)
        wav.writeframes(b"\x00\x00" * int(seconds * rate))
    return path


@pytest.fixture
def fake_engine(tmp_path: Path, monkeypatch: pytest.MonkeyPatch):
    """A WhisperServer whose process and HTTP layer are fakes."""
    procs: list[FakeProc] = []

    def fake_popen(cmd, **kwargs):
        procs.append(FakeProc())
        return procs[-1]

    ports = iter(range(40000, 40100))
    monkeypatch.setattr(engine_mod.proc, "popen", fake_popen)
    monkeypatch.setattr(engine_mod, "_assign_to_job_object", lambda p: None)
    monkeypatch.setattr(engine_mod, "_find_free_port", lambda: next(ports))
    monkeypatch.setattr(
        EngineCapabilities, "probe", classmethod(lambda cls, exe: cls.unknown())
    )
    monkeypatch.setattr(Path, "home", lambda: tmp_path)
    # Never let a test reach a real socket for the readiness probe.
    monkeypatch.setattr(requests, "get", lambda *a, **k: MagicMock(status_code=200))

    server = WhisperServer(
        _touch(tmp_path / "srv.exe"), _touch(tmp_path / "model.bin")
    )
    server._session = FakeSession()
    wav = _write_wav(tmp_path / "clip.wav", 1.0)
    return server, procs, wav


def _fail_probe_after_start(server: WhisperServer, failures: int = 1) -> None:
    """Make the next ``failures`` readiness GETs fail, then answer normally."""
    remaining = {"n": failures}

    def hook() -> None:
        if remaining["n"] > 0:
            remaining["n"] -= 1
            raise requests.ConnectionError("not answering")

    server._session.get_hook = hook


class TestHungServerRecovery:
    def test_timeout_restarts_the_server_once_then_retries(self, fake_engine) -> None:
        server, procs, wav = fake_engine
        server.start()
        _fail_probe_after_start(server)
        first_port = server.port
        server._session.post_outcomes = [requests.ReadTimeout("hung"), _ok_response("hola")]

        text = server.transcribe(wav)

        assert text == "hola"
        assert len(procs) == 2  # exactly one restart
        assert procs[0].terminated is True
        assert procs[1].terminated is False
        assert len(server._session.post_calls) == 2
        assert server.port != first_port
        assert server._session.post_calls[1]["url"].startswith(server.base_url)

    def test_a_second_timeout_is_not_retried_again(self, fake_engine) -> None:
        server, procs, wav = fake_engine
        server.start()
        _fail_probe_after_start(server)
        server._session.post_outcomes = [
            requests.ReadTimeout("hung"),
            requests.ReadTimeout("still hung"),
        ]

        with pytest.raises(requests.Timeout):
            server.transcribe(wav)

        assert len(procs) == 2
        assert len(server._session.post_calls) == 2

    def test_timeout_with_a_healthy_probe_does_not_restart(self, fake_engine) -> None:
        """Slow is not hung: keep the model loaded and surface the timeout."""
        server, procs, wav = fake_engine
        server.start()
        server._session.post_outcomes = [requests.ReadTimeout("slow"), _ok_response()]

        with pytest.raises(requests.Timeout):
            server.transcribe(wav)

        assert len(procs) == 1
        assert procs[0].terminated is False
        assert len(server._session.post_calls) == 1

    def test_timeout_with_a_failed_probe_restarts_exactly_once(self, fake_engine) -> None:
        server, procs, wav = fake_engine
        server.start()
        _fail_probe_after_start(server)
        server._session.post_outcomes = [requests.ReadTimeout("hung"), _ok_response("ok")]

        assert server.transcribe(wav) == "ok"
        assert len(procs) == 2

    def test_connection_error_with_live_process_does_not_restart(self, fake_engine) -> None:
        server, procs, wav = fake_engine
        server.start()
        server._session.post_outcomes = [
            requests.ConnectionError("reset"),
            _ok_response("hola"),
        ]

        assert server.transcribe(wav) == "hola"
        assert len(procs) == 1


class TestUserStopIsFinal:
    def test_ensure_alive_does_not_revive_a_stopped_server(self, fake_engine) -> None:
        server, procs, _ = fake_engine
        server.start()
        server.stop()

        with pytest.raises(engine_mod.EngineStoppedError):
            server.ensure_alive()

        assert len(procs) == 1

    def test_transcribe_after_stop_starts_no_process(self, fake_engine) -> None:
        server, procs, wav = fake_engine
        server.start()
        server.stop()

        with pytest.raises(engine_mod.EngineStoppedError):
            server.transcribe(wav)

        assert len(procs) == 1
        assert server._session.post_calls == []

    def test_stop_during_inference_skips_the_retry(self, fake_engine) -> None:
        """Unload/quit while a request is in flight must not spawn an orphan."""
        server, procs, wav = fake_engine
        server.start()

        def stop_then_fail():
            server.stop()
            raise requests.ConnectionError("server gone")

        server._session.post_outcomes = [stop_then_fail, _ok_response()]

        with pytest.raises(engine_mod.EngineStoppedError):
            server.transcribe(wav)

        assert len(procs) == 1
        assert len(server._session.post_calls) == 1

    def test_stop_during_a_restart_abandons_it(self, fake_engine) -> None:
        server, procs, _ = fake_engine
        server.start()
        stopper = threading.Thread(target=server.stop)

        def stop_while_waiting_for_readiness():
            if not stopper.is_alive() and not stopper.ident:
                stopper.start()
            raise requests.ConnectionError("still loading")

        server._session.get_hook = stop_while_waiting_for_readiness

        with pytest.raises(engine_mod.EngineStoppedError):
            server.restart()
        stopper.join(timeout=5)

        assert len(procs) == 2
        assert all(p.terminated for p in procs)

    def test_start_again_clears_the_stop(self, fake_engine) -> None:
        server, procs, _ = fake_engine
        server.start()
        server.stop()
        server.start()

        server.ensure_alive()  # does not raise

        assert len(procs) == 2
        assert procs[1].terminated is False


class TestInferenceTimeout:
    def test_short_audio_uses_the_floor(self) -> None:
        assert engine_mod.inference_timeout(2.0) == 120.0

    def test_scales_with_duration(self) -> None:
        assert engine_mod.inference_timeout(30.0) == 300.0

    def test_is_capped(self) -> None:
        assert engine_mod.inference_timeout(10_000.0) == 900.0

    def test_unknown_duration_uses_the_floor(self) -> None:
        assert engine_mod.inference_timeout(None) == 120.0

    def test_request_uses_the_timeout_for_the_clip_length(
        self, fake_engine, tmp_path: Path
    ) -> None:
        server, _, _ = fake_engine
        server.start()
        long_clip = _write_wav(tmp_path / "long.wav", 20.0)
        server._session.post_outcomes = [_ok_response()]

        server.transcribe(long_clip)

        assert server._session.post_calls[0]["timeout"] == 200.0


class TestLoopbackIgnoresProxy:
    def test_session_does_not_read_proxy_environment(
        self, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        monkeypatch.setenv("HTTP_PROXY", "http://proxy.invalid:3128")
        monkeypatch.setenv("http_proxy", "http://proxy.invalid:3128")
        server = WhisperServer(Path("e.exe"), Path("m.bin"))

        settings = server._session.merge_environment_settings(
            "http://127.0.0.1:9999/inference", {}, None, None, None
        )

        assert settings["proxies"] == {}
