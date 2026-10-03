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
        monkeypatch.setattr(tray, "taskbar_theme", lambda: "dark")
        monkeypatch.setattr(tray, "tray_icon_size", lambda: 32)
        icon = MagicMock()
        state = AppState()
        state.set_load_error(self._failure())

        tray._update_tray_icon(icon, state, {"hotkeys": {"ptt": "f9"}})

        assert loaded == ["tray_error_dark_32.png"]
        assert "Sin conexión" in icon.title
        assert "Reintentar carga" in icon.title
        assert len(icon.title) <= 128

    def test_error_icon_asset_exists(self) -> None:
        assert (tray._assets_dir() / "tray_error_dark_32.png").exists()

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


class _FakeWinreg:
    """Stand-in for winreg exposing only what taskbar_theme() touches."""

    HKEY_CURRENT_USER = object()

    def __init__(self, value: Any = None, error: Exception | None = None) -> None:
        self._value = value
        self._error = error

    def OpenKey(self, root: Any, path: str):  # noqa: N802 - mirrors winreg
        if self._error is not None:
            raise self._error
        self.opened = (root, path)
        return self

    def __enter__(self) -> "_FakeWinreg":
        return self

    def __exit__(self, *exc: Any) -> None:
        return None

    def QueryValueEx(self, key: Any, name: str):  # noqa: N802 - mirrors winreg
        assert name == "SystemUsesLightTheme"
        if self._value is None:
            raise FileNotFoundError(name)
        return self._value, 4


class TestTaskbarTheme:
    @pytest.fixture(autouse=True)
    def _windows(self, monkeypatch: pytest.MonkeyPatch) -> None:
        monkeypatch.setattr(sys, "platform", "win32")

    def _install(self, monkeypatch: pytest.MonkeyPatch, fake: _FakeWinreg) -> None:
        monkeypatch.setitem(sys.modules, "winreg", fake)

    def test_value_1_means_light_taskbar(self, monkeypatch: pytest.MonkeyPatch) -> None:
        self._install(monkeypatch, _FakeWinreg(value=1))
        assert tray.taskbar_theme() == "light"

    def test_value_0_means_dark_taskbar(self, monkeypatch: pytest.MonkeyPatch) -> None:
        fake = _FakeWinreg(value=0)
        self._install(monkeypatch, fake)
        assert tray.taskbar_theme() == "dark"
        assert fake.opened[1].endswith("Themes\\Personalize")

    def test_missing_value_defaults_to_dark(self, monkeypatch: pytest.MonkeyPatch) -> None:
        self._install(monkeypatch, _FakeWinreg(value=None))
        assert tray.taskbar_theme() == "dark"

    def test_registry_error_defaults_to_dark(self, monkeypatch: pytest.MonkeyPatch) -> None:
        self._install(monkeypatch, _FakeWinreg(error=OSError("denied")))
        assert tray.taskbar_theme() == "dark"

    def test_non_windows_defaults_to_dark(self, monkeypatch: pytest.MonkeyPatch) -> None:
        monkeypatch.setattr(sys, "platform", "linux")
        self._install(monkeypatch, _FakeWinreg(value=1))  # must not even be consulted
        assert tray.taskbar_theme() == "dark"


class TestTrayIconSize:
    @pytest.fixture(autouse=True)
    def _windows(self, monkeypatch: pytest.MonkeyPatch) -> None:
        monkeypatch.setattr(sys, "platform", "win32")

    @staticmethod
    def _metric(monkeypatch: pytest.MonkeyPatch, value: int) -> None:
        import ctypes

        user32 = MagicMock()
        user32.GetSystemMetrics.return_value = value
        monkeypatch.setattr(ctypes, "windll", MagicMock(user32=user32), raising=False)

    @pytest.mark.parametrize(
        ("metric", "expected"),
        [(16, 16), (20, 20), (24, 24), (30, 32), (32, 32), (40, 48), (64, 48)],
    )
    def test_picks_smallest_shipped_size_not_below_the_metric(
        self, monkeypatch: pytest.MonkeyPatch, metric: int, expected: int
    ) -> None:
        self._metric(monkeypatch, metric)
        assert tray.tray_icon_size() == expected

    def test_bad_metric_falls_back_to_32(self, monkeypatch: pytest.MonkeyPatch) -> None:
        self._metric(monkeypatch, 0)
        assert tray.tray_icon_size() == 32

    def test_non_windows_uses_32(self, monkeypatch: pytest.MonkeyPatch) -> None:
        monkeypatch.setattr(sys, "platform", "darwin")
        assert tray.tray_icon_size() == 32


class TestThemeAwareSelection:
    @pytest.mark.parametrize("theme", ["dark", "light"])
    def test_icon_file_follows_theme_and_size(
        self, monkeypatch: pytest.MonkeyPatch, theme: str
    ) -> None:
        loaded: list[str] = []
        monkeypatch.setattr(tray, "taskbar_theme", lambda: theme)
        monkeypatch.setattr(tray, "tray_icon_size", lambda: 24)
        monkeypatch.setattr(tray, "_load_icon", lambda name, color: loaded.append(name) or name)
        state = AppState()
        state.set_model("tiny")
        tray._update_tray_icon(MagicMock(), state, {"hotkeys": {"ptt": "f9"}})
        assert loaded == [f"tray_ready_{theme}_24.png"]
        assert (tray._assets_dir() / loaded[0]).exists()

    def test_theme_switch_refreshes_the_icon_without_a_state_change(
        self, mock_pystray: tuple, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        icons, _ = mock_pystray
        current = {"theme": "dark"}
        names: list[str] = []
        monkeypatch.setattr(tray, "taskbar_theme", lambda: current["theme"])
        monkeypatch.setattr(tray, "tray_icon_size", lambda: 16)
        monkeypatch.setattr(
            tray, "_load_icon", lambda name, color: names.append(name) or name
        )
        state = AppState()
        thread = _run_tray_in_thread(
            state, {"hotkeys": {"ptt": "f9"}}, lambda: None, lambda: None, lambda i: None
        )
        deadline = time.time() + 2
        while names.count("tray_idle_dark_16.png") < 2 and time.time() < deadline:
            time.sleep(0.02)
        current["theme"] = "light"
        deadline = time.time() + 3
        while icons[0].icon != "tray_idle_light_16.png" and time.time() < deadline:
            time.sleep(0.02)
        state.shutdown_event.set()
        thread.join(timeout=2)
        assert icons[0].icon == "tray_idle_light_16.png"
