"""Icon set: generator output, tray file naming and state-to-file mapping."""

from __future__ import annotations

import importlib.util
import pathlib
import struct
from types import SimpleNamespace
from unittest.mock import MagicMock

import pytest
from PIL import Image

from whisperkey import tray
from whisperkey.state import AppState

PROJECT_ROOT = pathlib.Path(__file__).parent.parent.resolve()
ICONS_DIR = PROJECT_ROOT / "assets" / "icons"


def _load_generator():
    spec = importlib.util.spec_from_file_location(
        "generate_icons", PROJECT_ROOT / "tools" / "generate_icons.py"
    )
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


gen = _load_generator()


@pytest.fixture(scope="module")
def generated(tmp_path_factory: pytest.TempPathFactory) -> pathlib.Path:
    out = tmp_path_factory.mktemp("icons")
    gen.generate_all(out)
    return out


class TestTrayFiles:
    def test_every_state_theme_size_exists(self, generated: pathlib.Path) -> None:
        for state in gen.STATES:
            for theme in gen.THEMES:
                for size in gen.TRAY_SIZES:
                    path = generated / tray.tray_icon_filename(state, theme, size)
                    assert path.exists(), f"missing {path.name}"
                    assert Image.open(path).size == (size, size)

    def test_committed_assets_match_the_scheme(self) -> None:
        """What ships in the repo (and PyInstaller bundles) has every file."""
        for state in gen.STATES:
            for theme in gen.THEMES:
                for size in gen.TRAY_SIZES:
                    name = tray.tray_icon_filename(state, theme, size)
                    assert (ICONS_DIR / name).exists(), f"{name} not committed"

    def test_runtime_and_generator_agree_on_naming_and_sizes(self) -> None:
        assert tuple(tray.TRAY_ICON_SIZES) == tuple(gen.TRAY_SIZES)
        assert tray.tray_icon_filename("ready", "dark", 24) == gen.tray_icon_name(
            "ready", "dark", 24
        )

    def test_background_is_transparent_not_a_disc(self, generated: pathlib.Path) -> None:
        img = Image.open(generated / "tray_idle_dark_32.png").convert("RGBA")
        assert img.getpixel((0, 0))[3] == 0
        assert img.getpixel((31, 31))[3] == 0

    def test_dark_taskbar_glyph_is_light_and_light_taskbar_glyph_is_dark(
        self, generated: pathlib.Path
    ) -> None:
        def mean_rgb(name: str) -> float:
            img = Image.open(generated / name).convert("RGBA")
            data = img.tobytes()
            px = [data[i : i + 3] for i in range(0, len(data), 4) if data[i + 3] > 200]
            return sum(sum(p) / 3 for p in px) / len(px)

        assert mean_rgb("tray_idle_dark_48.png") > 200
        assert mean_rgb("tray_idle_light_48.png") < 60

    def test_states_differ_by_shape_not_only_by_color(self, generated: pathlib.Path) -> None:
        """Alpha masks (shape) must differ between all four states."""
        masks = {
            state: Image.open(generated / tray.tray_icon_filename(state, "dark", 32))
            .convert("RGBA")
            .getchannel("A")
            .tobytes()
            for state in gen.STATES
        }
        assert len(set(masks.values())) == 4

    def test_unknown_state_is_rejected(self) -> None:
        with pytest.raises(ValueError):
            gen.render_tray_icon("bogus", "dark", 16)


class TestAppIcon:
    def test_ico_contains_all_sizes(self, generated: pathlib.Path) -> None:
        sizes = Image.open(generated / "app.ico").info["sizes"]
        assert sizes == {(s, s) for s in (16, 20, 24, 32, 40, 48, 64, 256)}

    def test_committed_ico_contains_all_sizes(self) -> None:
        sizes = Image.open(ICONS_DIR / "app.ico").info["sizes"]
        assert sizes == {(s, s) for s in (16, 20, 24, 32, 40, 48, 64, 256)}

    def test_corners_are_transparent(self) -> None:
        img = gen.render_app_icon(256)
        assert img.getpixel((0, 0))[3] == 0
        assert img.getpixel((128, 128))[3] == 255

    def test_icns_has_retina_entries(self, generated: pathlib.Path) -> None:
        data = (generated / "app.icns").read_bytes()
        assert data[:4] == b"icns"
        assert struct.unpack(">I", data[4:8])[0] == len(data)
        types = []
        offset = 8
        while offset < len(data):
            code, size = struct.unpack(">4sI", data[offset : offset + 8])
            types.append(code)
            offset += size
        for retina in (b"ic11", b"ic12", b"ic13", b"ic14"):
            assert retina in types
        assert b"ic10" in types

    def test_svg_masters_are_generated(self, generated: pathlib.Path) -> None:
        mic = (generated / "source" / "mic.svg").read_text(encoding="utf-8")
        assert "<svg" in mic and "viewBox=\"0 0 16 16\"" in mic
        assert (generated / "source" / "app_icon.svg").exists()
        assert (ICONS_DIR / "source" / "mic.svg").exists()


class TestStateToFile:
    @pytest.mark.parametrize("status", ["idle", "loading", "ready", "error"])
    def test_update_tray_icon_loads_the_file_for_its_state(
        self, monkeypatch: pytest.MonkeyPatch, status: str
    ) -> None:
        loaded: list[str] = []
        monkeypatch.setattr(
            tray, "_load_icon", lambda name, color: loaded.append(name) or MagicMock()
        )
        state = AppState()
        if status == "loading":
            state.set_loading(True)
        elif status == "ready":
            state.set_model("tiny")
        elif status == "error":
            state.set_load_error(SimpleNamespace(tray="Error"))
        tray._update_tray_icon(MagicMock(), state, {"hotkeys": {"ptt": "f9"}})
        assert len(loaded) == 1
        assert loaded[0].startswith(f"tray_{status}_")
        assert (tray._assets_dir() / loaded[0]).exists()
