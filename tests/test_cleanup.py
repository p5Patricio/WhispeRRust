"""Leftovers of the faster-whisper / PyTorch era must stay gone."""

from __future__ import annotations

import ast
import pathlib
import sys
import types
from unittest.mock import MagicMock

import pytest

ROOT = pathlib.Path(__file__).resolve().parent.parent
HEAVY = {"torch", "faster_whisper", "ctranslate2"}


def _imported_roots(path: pathlib.Path) -> set[str]:
    tree = ast.parse(path.read_text(encoding="utf-8"))
    found: set[str] = set()
    for node in ast.walk(tree):
        if isinstance(node, ast.Import):
            found |= {alias.name.split(".")[0] for alias in node.names}
        elif isinstance(node, ast.ImportFrom) and node.module:
            found.add(node.module.split(".")[0])
    return found


def test_no_script_imports_the_old_engine_stack() -> None:
    scripts = [ROOT / "install.py", *(ROOT / "tools").glob("*.py")]
    offenders = {p.name: _imported_roots(p) & HEAVY for p in scripts}
    assert {name: mods for name, mods in offenders.items() if mods} == {}


def test_install_script_does_not_install_pytorch() -> None:
    source = (ROOT / "install.py").read_text(encoding="utf-8").lower()
    assert "pytorch" not in source
    assert '"torch"' not in source


def test_install_script_really_asks_about_autostart(monkeypatch) -> None:
    sys.modules.pop("install", None)
    monkeypatch.syspath_prepend(str(ROOT))
    import install

    platform = MagicMock()
    monkeypatch.setattr(install, "platform", platform)

    monkeypatch.setattr("builtins.input", lambda _prompt="": "n")
    install.generate_launcher()
    platform.setup_autostart.assert_not_called()

    monkeypatch.setattr("builtins.input", lambda _prompt="": "s")
    install.generate_launcher()
    platform.setup_autostart.assert_called_once_with()


def test_install_script_without_a_terminal_does_not_enable_autostart(monkeypatch) -> None:
    monkeypatch.syspath_prepend(str(ROOT))
    import install

    platform = MagicMock()
    monkeypatch.setattr(install, "platform", platform)

    def no_terminal(_prompt=""):
        raise EOFError

    monkeypatch.setattr("builtins.input", no_terminal)
    install.generate_launcher()
    platform.setup_autostart.assert_not_called()


@pytest.mark.skipif(sys.platform != "win32", reason="Windows autostart")
class TestFrozenAutostartRemoval:
    @staticmethod
    def _platform(monkeypatch, tmp_path):
        from whisperkey.platform.windows import WindowsPlatform

        fake_winreg = types.SimpleNamespace(
            HKEY_CURRENT_USER=object(),
            KEY_SET_VALUE=2,
            OpenKey=MagicMock(side_effect=FileNotFoundError),
            DeleteValue=MagicMock(),
        )
        # Never touch the real registry: a developer's own autostart lives there.
        monkeypatch.setitem(sys.modules, "winreg", fake_winreg)
        monkeypatch.setenv("APPDATA", str(tmp_path))
        platform = WindowsPlatform()
        monkeypatch.setattr(platform, "_is_frozen", lambda: True)
        return platform

    def test_stale_startup_launcher_is_removed(self, monkeypatch, tmp_path) -> None:
        platform = self._platform(monkeypatch, tmp_path)
        stale = platform._get_startup_path()
        stale.parent.mkdir(parents=True)
        stale.write_text("old dev launcher", encoding="utf-8")

        platform.remove_autostart()

        assert not stale.exists()

    def test_no_launcher_is_not_an_error(self, monkeypatch, tmp_path) -> None:
        self._platform(monkeypatch, tmp_path).remove_autostart()
