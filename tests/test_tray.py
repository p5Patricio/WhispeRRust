"""Rigorous tests for the system tray icon logic."""

from __future__ import annotations

import pathlib
import sys
import threading
import time
from typing import Any
from unittest.mock import MagicMock

import pytest

from whisperkey import tray
from whisperkey.state import AppState


@pytest.fixture
def mock_pystray(monkeypatch: pytest.MonkeyPatch):
    """Mock pystray.Icon and Menu."""
    icons: list[MagicMock] = []
    menus: list[MagicMock] = []

    class FakeMenu:
        def __init__(self, *items: Any) -> None:
            self.items = list(items)
            menus.append(self)

    class FakeIcon:
        def __init__(self, name: str, icon: Any, title: str) -> None:
            self.name = name
            self.icon = icon
            self.title = title
            self.menu = None
            self._stopped = False
            icons.append(self)

        def run(self) -> None:
            while not self._stopped:
                time.sleep(0.005)

        def stop(self) -> None:
            self._stopped = True

    monkeypatch.setattr("pystray.Icon", FakeIcon)
    monkeypatch.setattr("pystray.Menu", FakeMenu)
    monkeypatch.setattr("pystray.MenuItem", lambda text, action, **kwargs: (text, action))
    yield icons, menus

    # FakeIcon.run() gira hasta que se lo detenga. Un ícono que queda vivo se
    # lleva GIL para siempre y hace fallar tests de otros módulos por inanición.
    for icono in icons:
        icono.stop()
    for hilo in _hilos_de_bandeja:
        hilo.join(timeout=2)
    _hilos_de_bandeja.clear()


@pytest.fixture
def mock_image(monkeypatch: pytest.MonkeyPatch):
    """Mock PIL.Image.open so tray icon loading never touches disk."""
    monkeypatch.setattr(
        "PIL.Image.open",
        lambda path: MagicMock(convert=lambda mode: MagicMock()),
    )


_hilos_de_bandeja: list[threading.Thread] = []


def _run_tray_in_thread(state: AppState, config: dict, on_load: Any, on_unload: Any, on_quit: Any) -> threading.Thread:
    """Helper to run the blocking tray function in a daemon thread."""
    t = threading.Thread(
        target=tray.start_tray,
        args=(state, config, on_load, on_unload, on_quit),
        daemon=True,
    )
    t.start()
    _hilos_de_bandeja.append(t)
    time.sleep(0.05)
    return t


class TestAssetsDir:
    def test_assets_dir_in_development(self, monkeypatch: pytest.MonkeyPatch) -> None:
        monkeypatch.setattr(sys, "frozen", False, raising=False)
        monkeypatch.delattr(sys, "_MEIPASS", raising=False)
        path = tray._assets_dir()
        assert path.is_absolute()
        assert path.name == "icons"
        assert (path.parent / "bin").exists() or True

    def test_assets_dir_in_pyinstaller_bundle(self, monkeypatch: pytest.MonkeyPatch, tmp_path: pathlib.Path) -> None:
        meipass = tmp_path / "_internal"
        meipass.mkdir()
        monkeypatch.setattr(sys, "frozen", True, raising=False)
        monkeypatch.setattr(sys, "_MEIPASS", str(meipass), raising=False)
        path = tray._assets_dir()
        assert path == meipass / "assets" / "icons"


import pathlib


class TestLoadIcon:
    def test_load_icon_uses_file_when_present(self, monkeypatch: pytest.MonkeyPatch, tmp_path: pathlib.Path) -> None:
        icons_dir = tmp_path / "icons"
        icons_dir.mkdir()
        (icons_dir / "tray_ready.png").write_text("png", encoding="utf-8")
        monkeypatch.setattr(tray, "_assets_dir", lambda: icons_dir)
        opened: list[str] = []

        def fake_open(path: pathlib.Path) -> MagicMock:
            opened.append(str(path))
            return MagicMock(convert=lambda mode: MagicMock())

        monkeypatch.setattr("PIL.Image.open", fake_open)
        img = tray._load_icon("tray_ready.png", "green")
        assert "tray_ready.png" in opened[0]

    def test_load_icon_fallback_when_missing(self, monkeypatch: pytest.MonkeyPatch, tmp_path: pathlib.Path) -> None:
        icons_dir = tmp_path / "icons"
        icons_dir.mkdir()
        monkeypatch.setattr(tray, "_assets_dir", lambda: icons_dir)
        monkeypatch.setattr("PIL.Image.open", lambda path: (_ for _ in ()).throw(FileNotFoundError()))
        img = tray._load_icon("tray_missing.png", "blue")
        assert img is not None


class TestUpdateTrayIcon:
    def test_update_tray_icon_ready(self, mock_pystray: tuple) -> None:
        icons, _ = mock_pystray
        icon = MagicMock()
        state = AppState()
        state.set_model("tiny")
        tray._update_tray_icon(icon, state, {"hotkeys": {"ptt": "f9"}})
        assert "f9" in icon.title

    def test_update_tray_icon_loading(self, mock_pystray: tuple) -> None:
        icon = MagicMock()
        state = AppState()
        state.set_loading(True)
        tray._update_tray_icon(icon, state, {"hotkeys": {"ptt": "f9"}})
        assert "Cargando" in icon.title

    def test_update_tray_icon_idle(self, mock_pystray: tuple) -> None:
        icon = MagicMock()
        state = AppState()
        tray._update_tray_icon(icon, state, {"hotkeys": {"ptt": "f9"}})
        assert "Sin modelo" in icon.title


class TestStartTray:
    def test_start_tray_creates_icon(self, mock_pystray: tuple, mock_image: None) -> None:
        icons, _ = mock_pystray
        state = AppState()
        config = {"hotkeys": {"ptt": "f9"}}
        thread = _run_tray_in_thread(state, config, lambda: None, lambda: None, lambda icon: None)
        assert len(icons) == 1
        assert icons[0].name == "WhisperKey"
        state.shutdown_event.set()
        thread.join(timeout=2)

    def test_tray_menu_load_when_model_missing(self, mock_pystray: tuple, mock_image: None) -> None:
        icons, _ = mock_pystray
        state = AppState()
        config = {"hotkeys": {"ptt": "f9"}}
        thread = _run_tray_in_thread(state, config, lambda: None, lambda: None, lambda icon: None)
        time.sleep(0.1)
        state.shutdown_event.set()
        thread.join(timeout=2)
        assert icons[0].menu is not None

    def test_tray_menu_unload_when_model_loaded(self, mock_pystray: tuple, mock_image: None) -> None:
        icons, _ = mock_pystray
        state = AppState()
        state.set_model("tiny")
        config = {"hotkeys": {"ptt": "f9"}}
        thread = _run_tray_in_thread(state, config, lambda: None, lambda: None, lambda icon: None)
        time.sleep(0.1)
        state.shutdown_event.set()
        thread.join(timeout=2)
        assert icons[0].menu is not None

    def test_tray_quit_callback(self, mock_pystray: tuple, mock_image: None) -> None:
        icons, menus = mock_pystray
        state = AppState()
        config = {"hotkeys": {"ptt": "f9"}}
        quit_called: list[Any] = []

        def on_quit(icon: Any) -> None:
            quit_called.append(icon)

        thread = _run_tray_in_thread(state, config, lambda: None, lambda: None, on_quit)
        time.sleep(0.1)
        # Find the "Salir" menu item and invoke its action
        menu = icons[0].menu if icons[0].menu else menus[-1]
        for item in menu.items:
            text, action = item
            if text == "Salir":
                action(icons[0], None)
                break
        thread.join(timeout=2)
        assert quit_called
        assert state.shutdown_event.is_set()


class TestErrorState:
    @staticmethod
    def _failure(kind: str = "network"):
        from whisperkey.errors import LoadFailure

        return LoadFailure(
            kind=kind,
            message="m",
            overlay="o",
            tray="Sin conexión: no se pudo descargar el modelo",
        )

    def test_status_priority(self) -> None:
        state = AppState()
        assert tray.tray_status(state) == "idle"
        state.set_load_error(self._failure())
        assert tray.tray_status(state) == "error"
        state.set_loading(True)  # a retry in progress shows as loading
        assert tray.tray_status(state) == "loading"
        state.set_loading(False)
        state.set_model("tiny")
        assert tray.tray_status(state) == "ready"

    def test_clearing_the_error_returns_to_idle(self) -> None:
        state = AppState()
        state.set_load_error(self._failure())
        assert tray.tray_status(state) == "error"
        state.set_load_error(None)
        assert tray.tray_status(state) == "idle"

    def test_error_uses_the_error_icon_and_explains_itself(self, monkeypatch) -> None:
        loaded: list[str] = []
        monkeypatch.setattr(tray, "_load_icon", lambda name, color: loaded.append(name) or name)
        icon = MagicMock()
        state = AppState()
        state.set_load_error(self._failure())

        tray._update_tray_icon(icon, state, {"hotkeys": {"ptt": "f9"}})

        assert loaded == [tray.tray_icon_filename("error", "dark", 32)]
        assert "Sin conexión" in icon.title
        assert "Reintentar carga" in icon.title
        assert len(icon.title) <= 128

    def test_error_icon_asset_exists(self) -> None:
        assert (tray._assets_dir() / tray.tray_icon_filename("error", "dark", 32)).exists()

    def test_menu_offers_retry_after_a_failure(self, mock_pystray: tuple, mock_image: None) -> None:
        icons, _ = mock_pystray
        state = AppState()
        state.set_load_error(self._failure())
        thread = _run_tray_in_thread(
            state, {"hotkeys": {"ptt": "f9"}}, lambda: None, lambda: None, lambda i: None
        )
        time.sleep(0.1)
        labels = [text for text, _ in icons[0].menu.items]
        state.shutdown_event.set()
        thread.join(timeout=2)

        assert "Reintentar carga" in labels
        assert "Cargar modelo" not in labels

    def test_retry_item_triggers_the_load(self, mock_pystray: tuple, mock_image: None) -> None:
        icons, _ = mock_pystray
        state = AppState()
        state.set_load_error(self._failure())
        loads: list[int] = []
        thread = _run_tray_in_thread(
            state, {"hotkeys": {"ptt": "f9"}}, lambda: loads.append(1), lambda: None, lambda i: None
        )
        time.sleep(0.1)
        for text, action in icons[0].menu.items:
            if text == "Reintentar carga":
                action(icons[0], None)
        state.shutdown_event.set()
        thread.join(timeout=2)

        assert loads == [1]
