"""Settings window rules: labels, validation, restart detection and history."""

from __future__ import annotations

import copy
import subprocess
from types import SimpleNamespace
from unittest.mock import MagicMock

import pytest

from whisperkey import config as config_module
from whisperkey import downloads, keys, restart, settings_gui
from whisperkey import settings_model as model


class TestModelLabels:
    def test_every_choice_round_trips_to_its_stored_value(self) -> None:
        choices = model.model_choices()
        for name, label in choices:
            assert model.model_value(label, choices) == name

    def test_labels_are_unique(self) -> None:
        labels = [label for _, label in model.model_choices()]
        assert len(labels) == len(set(labels))

    def test_stored_values_stay_the_ones_the_config_validates(self) -> None:
        for name, _ in model.model_choices():
            assert name in config_module.VALID_MODEL_NAMES

    def test_sizes_come_from_downloads(self) -> None:
        assert model.model_label("small").endswith(
            downloads.format_size_mb(downloads.MODEL_DOWNLOAD_MB["small"])
        )
        assert "3,0 GB" in model.model_label("large-v3")

    def test_labels_have_no_gpu_jargon(self) -> None:
        for _, label in model.model_choices():
            assert "VRAM" not in label
            assert "GB VRAM" not in label

    def test_auto_label(self) -> None:
        assert model.model_label("auto") == "Automático (recomendado)"

    def test_model_set_by_hand_is_not_replaced_on_save(self) -> None:
        choices = model.model_choices("large-v3-turbo")
        label = model.model_label("large-v3-turbo")
        assert (("large-v3-turbo", label)) in choices
        assert model.model_value(label, choices) == "large-v3-turbo"

    def test_unknown_label_falls_back_to_auto(self) -> None:
        assert model.model_value("algo raro") == "auto"

    def test_download_status_names_size_and_internet(self) -> None:
        text = model.model_status_text("small", downloaded=False)
        assert "466 MB" in text
        assert "internet" in text
        assert model.model_status_text("small", downloaded=True).startswith("Descargado")


class TestPositionLabels:
    def test_round_trip(self) -> None:
        for stored, label in model.POSITION_CHOICES:
            assert model.position_value(model.position_label(stored)) == stored
            assert "-" not in label  # no raw "bottom-right" shown to users

    def test_stored_values_are_the_valid_ones(self) -> None:
        stored = {value for value, _ in model.POSITION_CHOICES}
        assert stored == {"bottom-right", "bottom-left", "top-right", "top-left"}


VALID_FORM = {
    "channels": "1",
    "font_size": "14",
    "ptt": "F9",
    "toggle": "F10",
    "cancel": "Esc",
    "load_model_key": "",
}


class TestValidateForm:
    def test_valid_form_returns_stored_values(self) -> None:
        result = model.validate_form(VALID_FORM)
        assert result["audio"] == {"channels": 1}
        assert result["overlay"] == {"font_size": 14}
        assert result["hotkeys"] == {
            "ptt": "f9", "toggle": "f10", "cancel": "esc", "load_model_key": "",
        }

    def test_friendly_key_names_are_stored_as_pynput_names(self) -> None:
        result = model.validate_form({**VALID_FORM, "ptt": "Bloq Mayús"})
        assert result["hotkeys"]["ptt"] == "caps_lock"

    @pytest.mark.parametrize("bad", ["abc", "", "1.5", "0", "3"])
    def test_bad_channels_name_the_field(self, bad: str) -> None:
        with pytest.raises(model.SettingsInputError, match="Canales de audio"):
            model.validate_form({**VALID_FORM, "channels": bad})

    @pytest.mark.parametrize("bad", ["grande", "", "-3", "7", "500"])
    def test_bad_font_size_names_the_field(self, bad: str) -> None:
        with pytest.raises(model.SettingsInputError, match="Tamaño del texto"):
            model.validate_form({**VALID_FORM, "font_size": bad})

    @pytest.mark.parametrize("field", ["ptt", "toggle"])
    def test_required_hotkeys_cannot_be_empty(self, field: str) -> None:
        with pytest.raises(model.SettingsInputError, match="Falta la tecla"):
            model.validate_form({**VALID_FORM, field: "  "})

    def test_unknown_key_is_rejected_by_name(self) -> None:
        with pytest.raises(model.SettingsInputError, match="Mantener para hablar"):
            model.validate_form({**VALID_FORM, "ptt": "tecla inventada"})

    def test_optional_hotkeys_may_be_empty(self) -> None:
        result = model.validate_form({**VALID_FORM, "cancel": "", "load_model_key": ""})
        assert result["hotkeys"]["cancel"] == ""

    def test_same_key_twice_is_rejected(self) -> None:
        with pytest.raises(model.SettingsInputError, match="misma tecla"):
            model.validate_form({**VALID_FORM, "toggle": "f9"})

    def test_cancel_key_cannot_equal_the_dictation_key(self) -> None:
        with pytest.raises(model.SettingsInputError, match="misma tecla"):
            model.validate_form({**VALID_FORM, "ptt": "esc"})

    def test_errors_are_plain_language(self) -> None:
        with pytest.raises(model.SettingsInputError) as info:
            model.validate_form({**VALID_FORM, "channels": "abc"})
        assert "invalid literal" not in str(info.value)
        assert "int(" not in str(info.value)


class TestRestartDetection:
    @staticmethod
    def _cfg(**sections) -> dict:
        return config_module._deep_merge(config_module.DEFAULTS, sections)

    def test_nothing_changed(self) -> None:
        assert model.restart_required_changes(self._cfg(), self._cfg()) == []

    def test_live_settings_never_ask_for_a_restart(self) -> None:
        old = self._cfg()
        new = self._cfg(audio={"notification_sounds": False})
        assert model.restart_required_changes(old, new) == []

    def test_only_changed_startup_settings_are_listed(self) -> None:
        old = self._cfg()
        new = self._cfg(
            model={"name": "small"},
            hotkeys={"ptt": "f8"},
            audio={"notification_sounds": False},
        )
        assert model.restart_required_changes(old, new) == [
            "Modelo de voz", "Tecla «Mantener para hablar»",
        ]

    def test_list_and_string_toggle_compare_equal(self) -> None:
        old = self._cfg(hotkeys={"toggle": ["f10"]})
        new = self._cfg(hotkeys={"toggle": "F10"})
        assert model.restart_required_changes(old, new) == []

    def test_float_noise_is_not_a_change(self) -> None:
        old = self._cfg(overlay={"opacity": 0.85})
        new = self._cfg(overlay={"opacity": 0.8500001})
        assert model.restart_required_changes(old, new) == []

    def test_overlay_and_microphone_changes_are_listed(self) -> None:
        old = self._cfg()
        new = self._cfg(overlay={"position": "top-left"}, audio={"device": "USB Mic"})
        assert model.restart_required_changes(old, new) == [
            "Micrófono", "Posición del indicador",
        ]


class TestKeyNames:
    def test_friendly_names_round_trip(self) -> None:
        for stored in ("caps_lock", "ctrl_l", "esc", "f9", "space", "a"):
            assert keys.stored_key_name(keys.friendly_key_name(stored)) == stored

    def test_friendly_text_is_spanish(self) -> None:
        assert keys.friendly_key_name("caps_lock") == "Bloq Mayús"
        assert keys.friendly_key_name("ctrl_l") == "Ctrl izquierdo"
        assert keys.friendly_key_name("f9") == "F9"

    def test_unknown_names_are_kept(self) -> None:
        assert keys.friendly_key_name("media_play_pause") == "media_play_pause"

    def test_capture_names_special_keys_and_characters(self) -> None:
        from pynput import keyboard as kb

        assert keys.captured_key_name(kb.Key.caps_lock) == "caps_lock"
        assert keys.captured_key_name(kb.KeyCode.from_char("A")) == "a"

    def test_capture_refuses_keys_it_cannot_name(self) -> None:
        from pynput import keyboard as kb

        assert keys.captured_key_name(kb.KeyCode.from_vk(65)) is None
        assert keys.captured_key_name(kb.KeyCode.from_char("\x01")) is None
        assert keys.captured_key_name(kb.KeyCode.from_char(" ")) is None

    def test_conflicts_ignore_unassigned_keys(self) -> None:
        assert keys.find_hotkey_conflict("f9", "f10", "", "") is None
        assert keys.find_hotkey_conflict("f9", "f10", "f9") == ("ptt", "cancel")
        assert keys.find_hotkey_conflict("F9", "f9") == ("ptt", "toggle")


def _bare_gui(**attrs) -> settings_gui.SettingsGUI:
    """A SettingsGUI without a window: enough to exercise its logic."""
    gui = object.__new__(settings_gui.SettingsGUI)
    gui._window = MagicMock()
    for name, value in attrs.items():
        setattr(gui, name, value)
    return gui


class TestClearHistory:
    def test_declining_keeps_the_history(self, monkeypatch) -> None:
        clear = MagicMock()
        monkeypatch.setattr(settings_gui, "clear", clear)
        monkeypatch.setattr(settings_gui.messagebox, "askyesno", lambda *a, **k: False)
        gui = _bare_gui(_populate_history=MagicMock())

        gui._clear_history()

        clear.assert_not_called()
        gui._populate_history.assert_not_called()

    def test_confirming_clears_and_refreshes_without_rebuilding_the_window(
        self, monkeypatch
    ) -> None:
        clear = MagicMock()
        monkeypatch.setattr(settings_gui, "clear", clear)
        monkeypatch.setattr(settings_gui.messagebox, "askyesno", lambda *a, **k: True)
        gui = _bare_gui(_populate_history=MagicMock())

        gui._clear_history()

        clear.assert_called_once_with()
        gui._populate_history.assert_called_once_with()
        gui._window.destroy.assert_not_called()


def _entry(value: str):
    return SimpleNamespace(get=lambda: value)


def _save_gui(monkeypatch, **overrides) -> settings_gui.SettingsGUI:
    """A SettingsGUI whose widgets are stubs holding the default values."""
    saved = copy.deepcopy(config_module.DEFAULTS)
    values = {
        "_config": saved,
        "_running_config": copy.deepcopy(saved),
        "_model_choices": model.model_choices(),
        "_model_combo": _entry(model.model_label("auto")),
        "_device_audio_combo": _entry("Predeterminado del sistema"),
        "_sounds_enabled": _entry(True),
        "_channels": _entry("1"),
        "_ptt_entry": _entry("F9"),
        "_toggle_entry": _entry("F10"),
        "_cancel_entry": _entry("Esc"),
        "_load_model_entry": _entry(""),
        "_overlay_enabled": _entry(True),
        "_position_combo": _entry(model.position_label("bottom-right")),
        "_opacity_slider": _entry(0.85),
        "_font_size": _entry("14"),
        "_on_restart": None,
        "_show_message": MagicMock(),
        "_show_restart_prompt": MagicMock(),
        "_flash_saved": MagicMock(),
    }
    values.update(overrides)
    gui = _bare_gui(**values)
    write = MagicMock()
    monkeypatch.setattr(config_module, "write_config", write)
    monkeypatch.setattr(settings_gui, "get_platform", MagicMock())
    monkeypatch.setattr("whisperkey.sounds.set_enabled", MagicMock())
    gui._write = write
    return gui


class TestSave:
    def test_invalid_number_shows_a_plain_message_and_saves_nothing(self, monkeypatch) -> None:
        gui = _save_gui(monkeypatch, _font_size=_entry("grande"))

        gui._on_save()

        gui._write.assert_not_called()
        title, text = gui._show_message.call_args.args
        assert "Tamaño del texto" in text
        assert "invalid literal" not in text

    def test_empty_hotkey_saves_nothing(self, monkeypatch) -> None:
        gui = _save_gui(monkeypatch, _ptt_entry=_entry(""))

        gui._on_save()

        gui._write.assert_not_called()
        assert "Falta la tecla" in gui._show_message.call_args.args[1]

    def test_unchanged_startup_settings_do_not_ask_for_a_restart(self, monkeypatch) -> None:
        gui = _save_gui(monkeypatch, _sounds_enabled=_entry(False))

        gui._on_save()

        gui._write.assert_called_once()
        gui._show_restart_prompt.assert_not_called()
        gui._flash_saved.assert_called_once_with()

    def test_changed_hotkey_lists_it_in_the_restart_prompt(self, monkeypatch) -> None:
        gui = _save_gui(monkeypatch, _ptt_entry=_entry("F8"))

        gui._on_save()

        gui._write.assert_called_once()
        gui._show_restart_prompt.assert_called_once_with(["Tecla «Mantener para hablar»"])
        gui._flash_saved.assert_not_called()

    def test_postponed_change_still_counts_as_pending(self, monkeypatch) -> None:
        """The baseline is what the app runs with, not what was saved last time."""
        saved = copy.deepcopy(config_module.DEFAULTS)
        saved["hotkeys"]["ptt"] = "f8"  # saved earlier with "Más tarde"
        gui = _save_gui(monkeypatch, _config=saved, _ptt_entry=_entry("F8"))

        gui._on_save()

        gui._show_restart_prompt.assert_called_once_with(["Tecla «Mantener para hablar»"])

    def test_rarely_edited_audio_values_survive_the_save(self, monkeypatch) -> None:
        gui = _save_gui(monkeypatch)

        gui._on_save()

        written = gui._write.call_args.args[1]
        assert written["audio"]["sample_rate"] == 16000
        assert written["audio"]["queue_maxsize"] == 100


class TestRestartModule:
    def test_relaunch_command(self) -> None:
        assert restart.relaunch_command(True, "C:/app/WhisperKey.exe") == ["C:/app/WhisperKey.exe"]
        assert restart.relaunch_command(False, "python.exe") == ["python.exe", "-m", "whisperkey"]

    def test_normal_launch_does_not_wait_for_the_lock(self) -> None:
        platform = MagicMock()
        platform.acquire_single_instance_lock.return_value = (False, None)
        sleep = MagicMock()

        result = restart.acquire_lock_for_start(platform, environ={}, sleep=sleep)

        assert result == (False, None)
        sleep.assert_not_called()
        platform.acquire_single_instance_lock.assert_called_once()

    def test_restart_waits_until_the_old_instance_releases_the_lock(self) -> None:
        platform = MagicMock()
        handle = object()
        platform.acquire_single_instance_lock.side_effect = [
            (False, None), (False, None), (True, handle),
        ]
        env = {restart.RESTART_ENV: "1"}
        sleep = MagicMock()

        result = restart.acquire_lock_for_start(platform, environ=env, sleep=sleep)

        assert result == (True, handle)
        assert sleep.call_count == 2
        assert restart.RESTART_ENV not in env  # not inherited by later children

    def test_restart_gives_up_after_the_timeout(self) -> None:
        platform = MagicMock()
        platform.acquire_single_instance_lock.return_value = (False, None)
        clock = iter(range(0, 1000))

        result = restart.acquire_lock_for_start(
            platform, environ={restart.RESTART_ENV: "1"}, timeout=5,
            sleep=lambda _s: None, monotonic=lambda: float(next(clock)),
        )

        assert result == (False, None)

    def test_spawn_marks_the_child_as_a_restart(self, monkeypatch) -> None:
        popen = MagicMock()
        monkeypatch.setattr(subprocess, "Popen", popen)

        restart.spawn_replacement()

        command = popen.call_args.args[0]
        assert command[-2:] == ["-m", "whisperkey"] or command == [restart.sys.executable]
        assert popen.call_args.kwargs["env"][restart.RESTART_ENV] == "1"

    def test_spawn_failure_propagates_so_the_app_keeps_running(self, monkeypatch) -> None:
        monkeypatch.setattr(subprocess, "Popen", MagicMock(side_effect=OSError("no")))
        with pytest.raises(OSError):
            restart.spawn_replacement()
