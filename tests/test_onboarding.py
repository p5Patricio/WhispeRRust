"""First-run wizard rules: mic verdict, hotkey choice, tutorial text, saving."""

from __future__ import annotations

import tkinter as tk
from types import SimpleNamespace
from unittest.mock import MagicMock

import numpy as np
import pytest
from pynput import keyboard as kb

from whisperkey import config as config_module
from whisperkey import onboarding


class TestMicVerdict:
    def test_silence_is_silent(self) -> None:
        assert onboarding.mic_verdict(0.0, 0.0) == onboarding.MIC_SILENT
        assert onboarding.mic_verdict(0.0005, 0.002) == onboarding.MIC_SILENT

    def test_below_the_dictation_cutoff_is_silent(self) -> None:
        from whisperkey.transcription import _SILENCE_RMS_THRESHOLD

        assert onboarding.mic_verdict(_SILENCE_RMS_THRESHOLD * 0.9, 0.05) == onboarding.MIC_SILENT

    def test_audible_but_too_faint_is_quiet(self) -> None:
        assert onboarding.mic_verdict(0.005, 0.04) == onboarding.MIC_QUIET

    def test_normal_speech_is_good(self) -> None:
        assert onboarding.mic_verdict(0.03, 0.4) == onboarding.MIC_GOOD

    def test_thresholds_are_ordered(self) -> None:
        from whisperkey.transcription import _MAX_GAIN, _SILENCE_RMS_THRESHOLD, _TARGET_RMS

        assert _SILENCE_RMS_THRESHOLD < _TARGET_RMS / _MAX_GAIN

    def test_messages_are_plain_and_actionable(self) -> None:
        assert "muy bajo" in onboarding.MIC_MESSAGES[onboarding.MIC_QUIET]
        assert "Privacidad" in onboarding.MIC_MESSAGES[onboarding.MIC_SILENT]
        assert "Error" not in onboarding.MIC_ERROR_MESSAGE

    def test_measure_level(self) -> None:
        loud = np.full((100, 1), 0.5, dtype=np.float32)
        rms, peak = onboarding.measure_level([loud, loud * 0])
        assert peak == pytest.approx(0.5)
        assert rms == pytest.approx(0.5 / np.sqrt(2), rel=1e-3)

    def test_measure_level_without_audio(self) -> None:
        assert onboarding.measure_level([]) == (0.0, 0.0)

    def test_done_is_silent_test_does_not_claim_success(self, monkeypatch) -> None:
        played = MagicMock()
        monkeypatch.setattr(onboarding, "play_ready", played)
        wizard = object.__new__(onboarding.OnboardingWizard)
        wizard._mic_status = MagicMock()
        wizard._mic_btn = MagicMock()
        wizard._volume_bar = MagicMock()

        wizard._mic_test_done(onboarding.MIC_SILENT)

        text = wizard._mic_status.configure.call_args.kwargs["text"]
        assert "exitosa" not in text
        assert text == onboarding.MIC_MESSAGES[onboarding.MIC_SILENT]
        played.assert_not_called()

        wizard._mic_test_done(onboarding.MIC_GOOD)
        played.assert_called_once_with()


class TestPttChoice:
    def test_valid_key_is_accepted(self) -> None:
        assert onboarding.evaluate_ptt_capture(kb.Key.f8, "f10", "esc") == ("f8", None)

    def test_key_without_a_name_is_reported_not_replaced_by_f9(self) -> None:
        name, error = onboarding.evaluate_ptt_capture(kb.KeyCode.from_vk(65), "f10", "esc")
        assert name is None
        assert "no se puede usar" in error

    def test_cancel_key_is_rejected(self) -> None:
        name, error = onboarding.evaluate_ptt_capture(kb.Key.esc, "f10", "esc")
        assert name is None
        assert "cancelar" in error

    def test_toggle_key_is_rejected(self) -> None:
        name, error = onboarding.evaluate_ptt_capture(kb.Key.f10, "f10", "esc")
        assert name is None
        assert "empezar y terminar" in error

    def test_no_cancel_key_configured_allows_esc(self) -> None:
        assert onboarding.evaluate_ptt_capture(kb.Key.esc, "f10", "") == ("esc", None)

    def test_rejected_capture_keeps_the_previous_key(self) -> None:
        wizard = object.__new__(onboarding.OnboardingWizard)
        wizard._captured_ptt_key = "f9"
        wizard._hotkey_label = MagicMock()
        wizard._capture_btn = MagicMock()

        wizard._apply_capture(None, "Esa tecla no se puede usar. Prueba con otra.")

        assert wizard._captured_ptt_key == "f9"
        shown = wizard._hotkey_label.configure.call_args.kwargs["text"]
        assert "no se puede usar" in shown and "F9" in shown
        wizard._capture_btn.configure.assert_called_with(state="normal")


class TestTutorial:
    def test_names_the_configured_keys(self) -> None:
        text = onboarding.tutorial_instructions("caps_lock", "f11", "esc")
        assert "Bloq Mayús" in text
        assert "F11" in text
        assert "Esc" in text

    def test_does_not_use_model_jargon(self) -> None:
        text = onboarding.tutorial_instructions("f9", "f10", "esc")
        assert "modelo" not in text.lower()
        assert "PTT" not in text and "Toggle" not in text

    def test_explains_where_the_app_lives(self) -> None:
        text = onboarding.tutorial_instructions("f9", "f10", "")
        assert "bandeja" in text
        assert "«^»" in text

    def test_omits_the_cancel_tip_when_cancel_is_disabled(self) -> None:
        assert "descartar" not in onboarding.tutorial_instructions("f9", "f10", "")


class TestStepCount:
    def test_docstring_matches_the_steps(self) -> None:
        assert len(onboarding._STEP_TITLES) == 6
        assert "6 pasos" in onboarding.OnboardingWizard.__doc__


class TestFinishing:
    """Closing the wizard must always record first_run = false."""

    @staticmethod
    def _wizard(tmp_path, monkeypatch, combo) -> onboarding.OnboardingWizard:
        path = tmp_path / "config.toml"
        path.write_text(config_module.DEFAULT_TOML_CONTENT, encoding="utf-8")
        monkeypatch.setattr(config_module, "get_config_path", lambda: str(path))
        wizard = object.__new__(onboarding.OnboardingWizard)
        wizard._captured_ptt_key = "f8"
        wizard._selected_mic = None
        wizard._mic_combo = combo
        wizard._sounds_var = SimpleNamespace(get=lambda: False)
        wizard._config_path = path
        return wizard

    def test_saves_even_though_the_mic_widget_is_already_destroyed(
        self, tmp_path, monkeypatch
    ) -> None:
        def destroyed():
            raise tk.TclError("invalid command name")

        combo = SimpleNamespace(get=destroyed)
        wizard = self._wizard(tmp_path, monkeypatch, combo)
        wizard._selected_mic = "USB Microphone"  # remembered when leaving that step

        wizard._mark_first_run_done()

        saved = config_module.load_config(str(wizard._config_path))
        assert saved["app"]["first_run"] is False
        assert saved["hotkeys"]["ptt"] == "f8"
        assert saved["audio"]["device"] == "USB Microphone"
        assert saved["audio"]["notification_sounds"] is False

    def test_leaving_the_mic_step_remembers_the_choice(self, tmp_path, monkeypatch) -> None:
        wizard = self._wizard(
            tmp_path, monkeypatch, SimpleNamespace(get=lambda: "Headset")
        )

        wizard._remember_choices()

        assert wizard._selected_mic == "Headset"
