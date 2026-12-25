"""Tests for whisperkey.config canonical path and migration logic."""

from __future__ import annotations

import pathlib
import shutil
import sys
import tomllib

import pytest

from whisperkey import config as config_module


@pytest.fixture
def isolated_home(tmp_path: pathlib.Path, monkeypatch: pytest.MonkeyPatch):
    """Redirect Path.home() to a temp directory so tests never touch ~/.whisperkey."""
    home = tmp_path / "home"
    home.mkdir(parents=True)
    monkeypatch.setattr(pathlib.Path, "home", lambda: home)
    return home


@pytest.fixture(autouse=True)
def isolated_project_root(tmp_path: pathlib.Path, monkeypatch: pytest.MonkeyPatch):
    """Redirect project root to a temp directory so tests never touch the real config."""
    from whisperkey.platform import get_platform
    
    # Create a fake project root
    fake_root = tmp_path / "project"
    fake_root.mkdir(parents=True)
    
    # Mock get_project_root to return our fake root
    original_get_project_root = get_platform().get_project_root
    
    def fake_get_project_root():
        return fake_root
    
    monkeypatch.setattr(get_platform(), "get_project_root", fake_get_project_root)
    
    # Also mock _legacy_repo_config_path to use our fake root
    def fake_legacy_path():
        return fake_root / "config.toml"
    
    monkeypatch.setattr(config_module, "_legacy_repo_config_path", fake_legacy_path)
    
    return fake_root


@pytest.fixture(autouse=True)
def isolated_repo_root(tmp_path: pathlib.Path, monkeypatch: pytest.MonkeyPatch):
    """Redirect the legacy repo-root config path to a temp directory.

    This is autouse because every config call runs migration first, so we must
    ensure the real repo-root config.toml never leaks into the isolated home.
    """
    legacy = tmp_path / "repo" / "config.toml"
    legacy.parent.mkdir(parents=True)
    monkeypatch.setattr(
        config_module, "_legacy_repo_config_path", lambda: legacy
    )
    return legacy


class TestConfigPath:
    def test_get_config_path_is_absolute_and_under_project_root(
        self, isolated_home: pathlib.Path
    ) -> None:
        # In dev mode (not frozen), config should be in project root
        path = pathlib.Path(config_module.get_config_path())
        assert path.is_absolute()
        assert path.name == "config.toml"
        assert path.parent.exists()

    def test_get_config_path_idempotent(
        self, isolated_home: pathlib.Path
    ) -> None:
        first = config_module.get_config_path()
        second = config_module.get_config_path()
        assert first == second


class TestFirstRun:
    def test_is_first_run_true_when_missing(
        self, isolated_home: pathlib.Path
    ) -> None:
        assert config_module.is_first_run() is True

    def test_is_first_run_true_when_flag_true(
        self, isolated_home: pathlib.Path
    ) -> None:
        config_module.write_config(None, {"app": {"first_run": True}})
        assert config_module.is_first_run() is True

    def test_is_first_run_false_when_flag_false(
        self, isolated_home: pathlib.Path
    ) -> None:
        config_module.write_config(None, {"app": {"first_run": False}})
        assert config_module.is_first_run() is False


class TestLoadConfig:
    def test_load_config_creates_defaults_when_missing(
        self, isolated_home: pathlib.Path
    ) -> None:
        cfg = config_module.load_config()
        assert cfg["app"]["first_run"] is True
        assert cfg["hotkeys"]["ptt"] == "f9"
        assert cfg["audio"]["sample_rate"] == 16000
        canonical = pathlib.Path(config_module.get_config_path())
        assert canonical.exists()

    def test_load_config_merges_user_values(
        self, isolated_home: pathlib.Path
    ) -> None:
        config_module.write_config(None, {"model": {"name": "small"}})
        cfg = config_module.load_config()
        assert cfg["model"]["name"] == "small"
        assert cfg["hotkeys"]["ptt"] == "f9"

    def test_load_config_validates_invalid_position(
        self, isolated_home: pathlib.Path
    ) -> None:
        config_module.write_config(
            None, {"overlay": {"position": "invalid"}}
        )
        with pytest.raises(ValueError):
            config_module.load_config()


class TestWriteConfig:
    def test_write_config_preserves_comments_and_structure(
        self, isolated_home: pathlib.Path
    ) -> None:
        config_module.write_config(None, {"app": {"first_run": False}})
        text = pathlib.Path(config_module.get_config_path()).read_text(
            encoding="utf-8"
        )
        assert "# WhisperKey" in text
        assert "[model]" in text
        assert "[hotkeys]" in text
        assert 'first_run = false' in text

    def test_write_config_explicit_path(
        self, isolated_home: pathlib.Path, tmp_path: pathlib.Path
    ) -> None:
        explicit = tmp_path / "custom.toml"
        config_module.write_config(str(explicit), {"app": {"first_run": False}})
        assert explicit.exists()
        with open(explicit, "rb") as f:
            cfg = tomllib.load(f)
        assert cfg["app"]["first_run"] is False


class TestMigration:
    def test_legacy_config_is_migrated_to_canonical_path(
        self,
        isolated_home: pathlib.Path,
        isolated_repo_root: pathlib.Path,
    ) -> None:
        isolated_repo_root.write_text(
            '[app]\nfirst_run = false\n\n[model]\nname = "small"\n',
            encoding="utf-8",
        )
        cfg = config_module.load_config()
        canonical = pathlib.Path(config_module.get_config_path())
        assert canonical.exists()
        assert cfg["app"]["first_run"] is False
        assert cfg["model"]["name"] == "small"

    def test_migration_is_skipped_when_canonical_already_exists(
        self,
        isolated_home: pathlib.Path,
        isolated_repo_root: pathlib.Path,
    ) -> None:
        config_module.write_config(
            None, {"app": {"first_run": False}, "model": {"name": "base"}}
        )
        isolated_repo_root.write_text(
            'first_run = true\n[model]\nname = "small"\n',
            encoding="utf-8",
        )
        cfg = config_module.load_config()
        assert cfg["model"]["name"] == "base"

    def test_migration_no_legacy_file_creates_defaults(
        self, isolated_home: pathlib.Path
    ) -> None:
        cfg = config_module.load_config()
        assert cfg["app"]["first_run"] is True


@pytest.mark.skipif(
    sys.platform != "win32", reason="Windows-specific path assertions"
)
class TestWindowsPath:
    def test_config_path_uses_drive_letter_on_windows(
        self, isolated_home: pathlib.Path
    ) -> None:
        path = pathlib.Path(config_module.get_config_path())
        assert path.drive
        assert len(path.parts) >= 3


def test_defaults_ptt_is_f9() -> None:
    assert config_module.DEFAULTS["hotkeys"]["ptt"] == "f9"
    assert 'ptt = "f9"' in config_module.DEFAULT_TOML_CONTENT


def test_deep_merge_preserves_unmodified_sections() -> None:
    base = {
        "model": {"name": "tiny", "device": "cpu"},
        "transcription": {"prompt": "Custom prompt", "language": "es", "threads": 4},
        "app": {"first_run": False},
    }
    updates = {
        "model": {"name": "base"},
        "audio": {"sample_rate": 16000},
    }
    merged = config_module._deep_merge(base, updates)
    assert merged["transcription"]["prompt"] == "Custom prompt"
    assert merged["transcription"]["language"] == "es"
    assert merged["model"]["name"] == "base"
    assert merged["model"]["device"] == "cpu"
    assert merged["app"]["first_run"] is False



class TestValidation:
    """The whisper.cpp migration dropped config validation entirely.

    Without it an invalid model name became a 404 at download time and an
    unsupported channel count silently produced garbled audio.
    """

    def _config(self, **overrides) -> dict:
        cfg = config_module._deep_merge(config_module.DEFAULTS, {})
        for section, values in overrides.items():
            cfg[section].update(values)
        return cfg

    def test_defaults_are_valid(self) -> None:
        config_module._validate(self._config())

    def test_rejects_unknown_model_name(self) -> None:
        with pytest.raises(ValueError, match="model.name"):
            config_module._validate(self._config(model={"name": "gigante"}))

    @pytest.mark.parametrize("name", ["auto", "tiny", "base", "small", "medium", "large-v3"])
    def test_accepts_known_model_names(self, name: str) -> None:
        config_module._validate(self._config(model={"name": name}))

    def test_rejects_unknown_device(self) -> None:
        with pytest.raises(ValueError, match="model.device"):
            config_module._validate(self._config(model={"device": "tpu"}))

    @pytest.mark.parametrize("channels", [0, 3, "dos", 1.5])
    def test_rejects_invalid_channel_counts(self, channels) -> None:
        with pytest.raises(ValueError, match="audio.channels"):
            config_module._validate(self._config(audio={"channels": channels}))

    def test_rejects_low_sample_rate(self) -> None:
        with pytest.raises(ValueError, match="audio.sample_rate"):
            config_module._validate(self._config(audio={"sample_rate": 4000}))

    def test_rejects_negative_queue_maxsize(self) -> None:
        with pytest.raises(ValueError, match="audio.queue_maxsize"):
            config_module._validate(self._config(audio={"queue_maxsize": -1}))

    def test_rejects_non_positive_min_duration(self) -> None:
        with pytest.raises(ValueError, match="min_duration"):
            config_module._validate(self._config(transcription={"min_duration": 0}))

    def test_rejects_negative_threads(self) -> None:
        with pytest.raises(ValueError, match="threads"):
            config_module._validate(self._config(transcription={"threads": -2}))

    def test_rejects_beam_size_below_one(self) -> None:
        with pytest.raises(ValueError, match="beam_size"):
            config_module._validate(self._config(transcription={"beam_size": 0}))

    def test_rejects_non_string_language(self) -> None:
        with pytest.raises(ValueError, match="language"):
            config_module._validate(self._config(transcription={"language": 42}))

    def test_rejects_unknown_hotkey_name(self) -> None:
        with pytest.raises(ValueError, match="hotkeys.ptt"):
            config_module._validate(self._config(hotkeys={"ptt": "not_a_key"}))

    def test_rejects_unknown_toggle_and_optional_hotkeys(self) -> None:
        for name in ("toggle", "load_model_key", "cancel"):
            with pytest.raises(ValueError, match=f"hotkeys.{name}"):
                config_module._validate(self._config(hotkeys={name: "nope_key"}))

    def test_rejects_multi_key_toggle_list(self) -> None:
        with pytest.raises(ValueError, match="hotkeys.toggle"):
            config_module._validate(
                self._config(hotkeys={"toggle": ["ctrl", "alt", "d"]})
            )

    def test_accepts_single_element_toggle_list(self) -> None:
        config_module._validate(self._config(hotkeys={"toggle": ["f10"]}))

    def test_accepts_empty_optional_hotkeys(self) -> None:
        config_module._validate(
            self._config(hotkeys={"load_model_key": "", "cancel": ""})
        )


class TestDefaultTemplate:
    """write_config only persists keys present in DEFAULT_TOML_CONTENT."""

    def test_template_parses_and_validates(self) -> None:
        parsed = tomllib.loads(config_module.DEFAULT_TOML_CONTENT)
        config_module._validate(config_module._deep_merge(config_module.DEFAULTS, parsed))

    def test_template_covers_every_default_key(self) -> None:
        parsed = tomllib.loads(config_module.DEFAULT_TOML_CONTENT)
        missing = {
            f"{section}.{key}"
            for section, values in config_module.DEFAULTS.items()
            for key in values
            if key not in parsed.get(section, {})
        }
        assert not missing, f"claves que write_config no podría persistir: {missing}"

    def test_default_model_is_auto(self) -> None:
        parsed = tomllib.loads(config_module.DEFAULT_TOML_CONTENT)
        assert parsed["model"]["name"] == "auto"


class TestWriteConfigPersistence:
    """write_config must produce a file that load_config reads back unchanged."""

    def test_prompt_with_quotes_backslash_and_newline_round_trips(
        self, tmp_path: pathlib.Path
    ) -> None:
        path = tmp_path / "config.toml"
        prompt = 'Dijo "hola" en C:\\temp\\nuevo\nsegunda línea\ttab'
        config_module.write_config(str(path), {"transcription": {"prompt": prompt}})

        assert config_module.load_config(str(path))["transcription"]["prompt"] == prompt

    def test_audio_device_round_trips(self, tmp_path: pathlib.Path) -> None:
        path = tmp_path / "config.toml"
        config_module.write_config(
            str(path), {"audio": {"device": "Micrófono (USB Audio)"}}
        )

        assert (
            config_module.load_config(str(path))["audio"]["device"]
            == "Micrófono (USB Audio)"
        )

    def test_missing_audio_device_defaults_to_empty(
        self, tmp_path: pathlib.Path
    ) -> None:
        # Configs written by older versions have no [audio] device key.
        path = tmp_path / "config.toml"
        path.write_text("[audio]\nsample_rate = 16000\n", encoding="utf-8")

        assert config_module.load_config(str(path))["audio"]["device"] == ""

    def test_device_is_persisted_into_a_config_from_an_older_version(
        self, tmp_path: pathlib.Path
    ) -> None:
        # A pre-1.5 file has no `device` line under [audio]; write_config
        # rebuilds from the template, so the new key must still be saved.
        path = tmp_path / "config.toml"
        path.write_text(
            "[audio]\nsample_rate = 16000\nchannels = 1\n", encoding="utf-8"
        )

        config_module.write_config(str(path), {"audio": {"device": "Mic X"}})

        assert config_module.load_config(str(path))["audio"]["device"] == "Mic X"

    def test_write_leaves_no_temp_file_behind(self, tmp_path: pathlib.Path) -> None:
        config_dir = tmp_path / "cfg"
        config_dir.mkdir()
        path = config_dir / "config.toml"
        config_module.write_config(str(path), {"model": {"name": "small"}})
        config_module.write_config(str(path), {"model": {"name": "base"}})

        assert [p.name for p in config_dir.iterdir()] == ["config.toml"]

    def test_failed_write_keeps_previous_file_and_cleans_up(
        self, tmp_path: pathlib.Path, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        config_dir = tmp_path / "cfg"
        config_dir.mkdir()
        path = config_dir / "config.toml"
        config_module.write_config(str(path), {"model": {"name": "small"}})
        before = path.read_text(encoding="utf-8")

        def boom(*_args, **_kwargs):
            raise OSError("disk full")

        monkeypatch.setattr(config_module.os, "replace", boom)
        with pytest.raises(OSError):
            config_module.write_config(str(path), {"model": {"name": "base"}})

        assert path.read_text(encoding="utf-8") == before
        assert [p.name for p in config_dir.iterdir()] == ["config.toml"]


class TestHotkeyComboFallback:
    def test_multi_key_toggle_loads_with_default_and_warns(
        self, tmp_path: pathlib.Path, caplog: pytest.LogCaptureFixture
    ) -> None:
        path = tmp_path / "config.toml"
        path.write_text('[hotkeys]\ntoggle = ["ctrl", "alt", "d"]\n', encoding="utf-8")

        with caplog.at_level("WARNING"):
            cfg = config_module.load_config(str(path))

        assert cfg["hotkeys"]["toggle"] == config_module.DEFAULTS["hotkeys"]["toggle"]
        assert "ctrl" in caplog.text and "alt" in caplog.text
        assert cfg["hotkeys"]["ptt"] == "f9"

    def test_single_element_toggle_list_is_kept(self, tmp_path: pathlib.Path) -> None:
        path = tmp_path / "config.toml"
        path.write_text('[hotkeys]\ntoggle = ["f11"]\n', encoding="utf-8")

        assert config_module.load_config(str(path))["hotkeys"]["toggle"] == ["f11"]

    def test_unknown_key_name_still_raises(self, tmp_path: pathlib.Path) -> None:
        path = tmp_path / "config.toml"
        path.write_text('[hotkeys]\ntoggle = "not_a_key"\n', encoding="utf-8")

        with pytest.raises(ValueError, match="hotkeys.toggle"):
            config_module.load_config(str(path))


class TestCorruptConfig:
    def test_corrupt_file_is_backed_up_and_defaults_returned(
        self, tmp_path: pathlib.Path
    ) -> None:
        path = tmp_path / "config.toml"
        path.write_text('[transcription]\nprompt = "unterminated\n', encoding="utf-8")

        cfg = config_module.load_config(str(path))

        assert cfg == config_module.DEFAULTS
        backups = list(tmp_path.glob("config.toml.bak-*"))
        assert len(backups) == 1
        assert backups[0].read_text(encoding="utf-8").startswith("[transcription]")
        # A fresh, valid file replaces the broken one, so the next launch works.
        assert config_module.load_config(str(path))["model"]["name"] == "auto"

    def test_backup_failure_leaves_original_untouched_and_returns_defaults(
        self, tmp_path: pathlib.Path, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        config_dir = tmp_path / "cfg"
        config_dir.mkdir()
        path = config_dir / "config.toml"
        original = b'[transcription]\nprompt = "unterminated\n'
        path.write_bytes(original)

        def boom(*_args, **_kwargs):
            raise OSError("backup target is locked")

        monkeypatch.setattr(config_module.os, "replace", boom)

        cfg = config_module.load_config(str(path))

        assert cfg == config_module.DEFAULTS
        assert path.read_bytes() == original
        assert [p.name for p in config_dir.iterdir()] == ["config.toml"]

    def test_second_corruption_keeps_the_first_backup(
        self, tmp_path: pathlib.Path
    ) -> None:
        path = tmp_path / "config.toml"
        path.write_text("first = [broken\n", encoding="utf-8")
        config_module.load_config(str(path))
        path.write_text("second = [broken\n", encoding="utf-8")
        config_module.load_config(str(path))

        contents = sorted(
            p.read_text(encoding="utf-8") for p in tmp_path.glob("config.toml.bak-*")
        )
        assert contents == ["first = [broken\n", "second = [broken\n"]

    def test_backup_names_do_not_collide_within_the_same_second(
        self, tmp_path: pathlib.Path, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        monkeypatch.setattr(config_module, "_backup_timestamp", lambda: "20261004-120000")
        path = tmp_path / "config.toml"
        path.write_text("a = [broken\n", encoding="utf-8")
        config_module.load_config(str(path))
        path.write_text("b = [broken\n", encoding="utf-8")
        config_module.load_config(str(path))

        names = sorted(p.name for p in tmp_path.glob("config.toml.bak-*"))
        assert names == [
            "config.toml.bak-20261004-120000",
            "config.toml.bak-20261004-120000-1",
        ]

    def test_invalid_utf8_file_is_recovered(self, tmp_path: pathlib.Path) -> None:
        path = tmp_path / "config.toml"
        path.write_bytes(b'[model]\nname = "\xff\xfe\xfa"\n')

        cfg = config_module.load_config(str(path))

        assert cfg == config_module.DEFAULTS
        assert len(list(tmp_path.glob("config.toml.bak-*"))) == 1
        assert config_module.load_config(str(path))["model"]["name"] == "auto"

    def test_default_write_failure_returns_defaults_without_raising(
        self, tmp_path: pathlib.Path, monkeypatch: pytest.MonkeyPatch
    ) -> None:
        path = tmp_path / "config.toml"
        path.write_text("x = [broken\n", encoding="utf-8")

        def locked(*_args, **_kwargs):
            raise PermissionError("config.toml is locked")

        monkeypatch.setattr(config_module, "_write_default_config", locked)

        cfg = config_module.load_config(str(path))

        assert cfg == config_module.DEFAULTS
        # The corrupt file was moved to a backup before the failed write.
        assert len(list(tmp_path.glob("config.toml.bak-*"))) == 1
