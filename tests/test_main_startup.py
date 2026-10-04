"""Startup failure handling in the composition root."""

from __future__ import annotations

from unittest.mock import MagicMock

import pytest

from whisperkey import __main__ as app


def _start(**overrides):
    return app._start_input(
        state=MagicMock(),
        config={},
        overlay=MagicMock(),
        sounds=MagicMock(),
        on_load=None,
        on_unload=None,
        **overrides,
    )


class TestStartInput:
    def test_stream_failure_becomes_startup_error(self, monkeypatch) -> None:
        monkeypatch.setattr(
            app, "start_stream", MagicMock(side_effect=OSError("no input device"))
        )
        listener = MagicMock()
        monkeypatch.setattr(app, "start_listener", listener)

        with pytest.raises(app.StartupError, match="micrófono"):
            _start()
        listener.assert_not_called()

    def test_listener_failure_stops_stream_and_raises(self, monkeypatch) -> None:
        stream = object()
        monkeypatch.setattr(app, "start_stream", MagicMock(return_value=stream))
        monkeypatch.setattr(
            app, "start_listener", MagicMock(side_effect=ValueError("Hotkey no reconocida"))
        )
        stop = MagicMock()
        monkeypatch.setattr(app, "stop_stream", stop)

        with pytest.raises(app.StartupError, match="Hotkey no reconocida"):
            _start()
        stop.assert_called_once_with(stream)

    def test_success_returns_stream_and_listener(self, monkeypatch) -> None:
        stream, listener = object(), object()
        monkeypatch.setattr(app, "start_stream", MagicMock(return_value=stream))
        monkeypatch.setattr(app, "start_listener", MagicMock(return_value=listener))

        assert _start() == (stream, listener)


class TestFailStartup:
    def test_shows_dialog_releases_lock_and_exits(self, monkeypatch) -> None:
        from tkinter import messagebox

        shown = MagicMock()
        monkeypatch.setattr(messagebox, "showerror", shown)
        root, platform, lock = MagicMock(), MagicMock(), object()

        with pytest.raises(SystemExit) as excinfo:
            app._fail_startup("boom", root, platform, lock)

        assert excinfo.value.code == 1
        assert shown.call_args.args[1] == "boom"
        platform.release_single_instance_lock.assert_called_once_with(lock)
        root.destroy.assert_called_once()

    def test_still_exits_when_dialog_fails(self, monkeypatch) -> None:
        from tkinter import messagebox

        monkeypatch.setattr(
            messagebox, "showerror", MagicMock(side_effect=RuntimeError("no display"))
        )
        platform = MagicMock()

        with pytest.raises(SystemExit):
            app._fail_startup("boom", MagicMock(), platform, object())
        platform.release_single_instance_lock.assert_called_once()


class TestLoadConfigOrFail:
    @staticmethod
    def _run(monkeypatch, error: BaseException):
        monkeypatch.setattr(
            app.config_module, "load_config", MagicMock(side_effect=error)
        )
        fail = MagicMock(side_effect=SystemExit(1))
        monkeypatch.setattr(app, "_fail_startup", fail)
        with pytest.raises(SystemExit):
            app._load_config_or_fail("cfg.toml", MagicMock(), MagicMock(), object())
        return fail

    @pytest.mark.parametrize(
        "error",
        [
            ImportError("No module named pynput"),
            RuntimeError("unexpected"),
            ValueError("hotkeys.ptt no es válida"),
        ],
    )
    def test_any_load_failure_is_shown_to_the_user(self, monkeypatch, error) -> None:
        fail = self._run(monkeypatch, error)

        fail.assert_called_once()
        message = fail.call_args.args[0]
        assert "La configuración no es válida" in message
        assert str(error) in message
        assert "cfg.toml" in message

    def test_returns_the_loaded_config(self, monkeypatch) -> None:
        loaded = {"model": {"name": "auto"}}
        monkeypatch.setattr(
            app.config_module, "load_config", MagicMock(return_value=loaded)
        )

        assert (
            app._load_config_or_fail("cfg.toml", MagicMock(), MagicMock(), object())
            is loaded
        )
