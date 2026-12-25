"""Download sizes, their formatting, and the model choice they announce."""

from __future__ import annotations

from types import SimpleNamespace
from unittest.mock import MagicMock

import pytest

from whisperkey import config, downloads, onboarding, splash, transcription

_MIB = 1024 * 1024


class TestSizeTable:
    def test_every_selectable_model_has_a_size(self) -> None:
        for name in config.VALID_MODEL_NAMES:
            if name == "auto":
                continue
            assert downloads.model_download_mb(name), name

    def test_unknown_model_has_no_size(self) -> None:
        assert downloads.model_download_mb("nope") is None

    def test_sizes_grow_with_model_quality(self) -> None:
        sizes = [downloads.model_download_mb(n) for n in ("tiny", "base", "small", "medium", "large-v3")]
        assert sizes == sorted(sizes)


class TestFormatting:
    @pytest.mark.parametrize(
        "mb,expected",
        [(75, "75 MB"), (466, "466 MB"), (1500, "1,5 GB"), (3100, "3,0 GB")],
    )
    def test_format_size(self, mb: float, expected: str) -> None:
        assert downloads.format_size_mb(mb) == expected

    def test_progress_in_megabytes(self) -> None:
        assert downloads.format_progress(123 * _MIB, 466 * _MIB) == "123 de 466 MB"

    def test_progress_switches_to_gigabytes_for_big_files(self) -> None:
        text = downloads.format_progress(512 * _MIB, 3100 * _MIB)
        assert text == "0,5 de 3,0 GB"

    def test_progress_with_unknown_total(self) -> None:
        assert downloads.format_progress(50 * _MIB, 0) == "50 MB"

    def test_engine_and_model_downloads_are_told_apart(self) -> None:
        assert downloads.is_engine_download("motor GPU (CUDA)")
        assert downloads.is_engine_download("motor CPU")
        assert not downloads.is_engine_download("ggml-small.bin")

    def test_status_text_names_what_is_downloading(self) -> None:
        engine = downloads.download_status_text("motor GPU (CUDA)", 100 * _MIB, 670 * _MIB)
        model = downloads.download_status_text("ggml-small.bin", 123 * _MIB, 466 * _MIB)
        assert engine.startswith("Descargando motor de voz")
        assert model.startswith("Descargando modelo de voz")
        assert "123 de 466 MB" in model
        assert "26%" in model

    def test_status_text_without_total_has_no_percentage(self) -> None:
        assert "%" not in downloads.download_status_text("ggml-small.bin", 5 * _MIB, 0)


class TestDownloadSummary:
    def test_cpu_first_run_announces_size_and_internet(self) -> None:
        text = downloads.download_summary("small")
        assert "«small»" in text
        assert "466 MB" in text
        assert "conexión a internet solo esta primera vez" in text

    def test_gpu_adds_the_engine_to_the_total(self) -> None:
        text = downloads.download_summary("small", needs_gpu_engine=True)
        assert "670 MB" in text
        assert "Total aproximado: 1,1 GB" in text  # 466 + 670 = 1136 MB

    def test_installed_model_needs_no_internet(self) -> None:
        text = downloads.download_summary("small", model_present=True)
        assert "ya está en tu equipo" in text
        assert "No necesitas conexión" in text

    def test_installed_model_but_missing_gpu_engine_still_needs_internet(self) -> None:
        text = downloads.download_summary("small", model_present=True, needs_gpu_engine=True)
        assert "conexión a internet solo esta primera vez" in text

    def test_user_copy_has_no_jargon(self) -> None:
        text = downloads.download_summary("large-v3", needs_gpu_engine=True)
        for word in ("CUDA", "VRAM", "ggml", "GPU"):
            assert word not in text


class TestCpuModelCap:
    @staticmethod
    def _patch(monkeypatch, device: str, ram_gb: float, vram_mb: float | None = None) -> None:
        platform = SimpleNamespace(detect_gpu=lambda: (device, "x"))
        monkeypatch.setattr("whisperkey.platform.get_platform", lambda: platform)
        monkeypatch.setattr(
            "psutil.virtual_memory", lambda: SimpleNamespace(total=int(ram_gb * 1024 ** 3))
        )
        if vram_mb is not None:
            monkeypatch.setattr("shutil.which", lambda name: "nvidia-smi")
            monkeypatch.setattr(
                "whisperkey.proc.run",
                lambda *a, **k: SimpleNamespace(returncode=0, stdout=f"{vram_mb}\n"),
            )

    @pytest.mark.parametrize("ram_gb", [2, 4.5, 8, 12, 32, 64])
    def test_cpu_never_exceeds_small(self, monkeypatch, ram_gb: float) -> None:
        self._patch(monkeypatch, "cpu", ram_gb)
        assert config.detect_optimal_model({}) in ("tiny", "base", "small")

    def test_cpu_with_32_gb_picks_small(self, monkeypatch) -> None:
        self._patch(monkeypatch, "cpu", 32)
        assert config.detect_optimal_model({}) == "small"

    def test_apple_silicon_is_capped_too(self, monkeypatch) -> None:
        self._patch(monkeypatch, "mps", 32)
        assert config.detect_optimal_model({}) == "small"

    def test_small_machines_still_get_smaller_models(self, monkeypatch) -> None:
        self._patch(monkeypatch, "cpu", 3)
        assert config.detect_optimal_model({}) == "tiny"
        self._patch(monkeypatch, "cpu", 5)
        assert config.detect_optimal_model({}) == "base"

    @pytest.mark.parametrize(
        "vram_gb,expected", [(8, "small"), (12, "medium"), (24, "large-v3")]
    )
    def test_nvidia_gpu_mapping_is_unchanged(self, monkeypatch, vram_gb: int, expected: str) -> None:
        self._patch(monkeypatch, "cuda", 32, vram_mb=vram_gb * 1024)
        assert config.detect_optimal_model({}) == expected


class TestSplashDownloadText:
    def test_label_shows_megabytes_and_kind(self) -> None:
        label = MagicMock()
        fake = SimpleNamespace(_progress=None, _label=label)

        splash.SplashScreen._update_progress_ui(
            fake, 123 * _MIB, 466 * _MIB, 26.4, "ggml-small.bin"
        )

        text = label.configure.call_args.kwargs["text"]
        assert "Descargando modelo de voz" in text
        assert "123 de 466 MB" in text

    def test_engine_download_is_not_labelled_as_a_model(self) -> None:
        label = MagicMock()
        fake = SimpleNamespace(_progress=None, _label=label)

        splash.SplashScreen._update_progress_ui(
            fake, 10 * _MIB, 670 * _MIB, 1.5, "motor GPU (CUDA)"
        )

        assert "Descargando motor de voz" in label.configure.call_args.kwargs["text"]


class TestProgressBarDescription:
    def test_current_desc_tracks_the_download_in_flight(self) -> None:
        bar = transcription.CustomProgressBar(total=10, desc="motor CPU", disable=True)
        bar.close()
        assert transcription.CustomProgressBar.current_desc == "motor CPU"


class TestDetectHardware:
    @staticmethod
    def _patch(monkeypatch, device: str, engine_present: bool, model_present: bool) -> None:
        platform = SimpleNamespace(
            detect_gpu=lambda: (device, "x"),
            get_cuda_bin_dir=lambda: "cuda-dir",
        )
        monkeypatch.setattr(onboarding, "get_platform", lambda: platform)
        monkeypatch.setattr(config, "detect_optimal_model", lambda cfg: "small")
        monkeypatch.setattr(config, "is_model_downloaded", lambda name: model_present)
        monkeypatch.setattr(
            "whisperkey.engine.resolve_server_exe",
            lambda d: "server.exe" if engine_present else None,
        )

    def test_nvidia_machine_without_engine_needs_the_download(self, monkeypatch) -> None:
        self._patch(monkeypatch, "cuda", engine_present=False, model_present=False)
        info = onboarding.detect_hardware()
        assert info.has_nvidia_gpu and info.needs_gpu_engine
        assert info.model == "small" and not info.model_present

    def test_nvidia_machine_with_engine_does_not(self, monkeypatch) -> None:
        self._patch(monkeypatch, "cuda", engine_present=True, model_present=True)
        info = onboarding.detect_hardware()
        assert not info.needs_gpu_engine and info.model_present

    def test_cpu_machine_never_needs_the_gpu_engine(self, monkeypatch) -> None:
        self._patch(monkeypatch, "cpu", engine_present=False, model_present=False)
        info = onboarding.detect_hardware()
        assert not info.has_nvidia_gpu and not info.needs_gpu_engine


class TestHardwareStepDoesNotBlock:
    def test_probe_runs_on_a_worker_and_applies_via_after(self, monkeypatch) -> None:
        info = onboarding.HardwareInfo(True, 16.0, "small", False, True)
        monkeypatch.setattr(onboarding, "detect_hardware", lambda: info)
        scheduled: list = []
        window = SimpleNamespace(after=lambda ms, fn: scheduled.append(fn))
        wizard = SimpleNamespace(_window=window)
        applied: list = []
        wizard._apply_hardware = lambda visit, i: applied.append((visit, i))

        onboarding.OnboardingWizard._probe_hardware(wizard, 3)

        assert applied == []  # nothing touches widgets until the Tk thread runs it
        scheduled[0]()
        assert applied == [(3, info)]

    def test_stale_probe_is_ignored(self) -> None:
        labels = {n: MagicMock() for n in ("_hw_gpu", "_hw_ram", "_hw_model", "_hw_download")}
        wizard = SimpleNamespace(_hardware_visit=5, _current_step=1, **labels)
        info = onboarding.HardwareInfo(False, 8.0, "small", False, False)

        onboarding.OnboardingWizard._apply_hardware(wizard, 4, info)  # older visit

        for label in labels.values():
            label.configure.assert_not_called()

    def test_result_fills_labels_with_download_summary(self) -> None:
        labels = {n: MagicMock() for n in ("_hw_gpu", "_hw_ram", "_hw_model", "_hw_download")}
        wizard = SimpleNamespace(_hardware_visit=2, _current_step=1, **labels)
        info = onboarding.HardwareInfo(False, 15.7, "small", False, False)

        onboarding.OnboardingWizard._apply_hardware(wizard, 2, info)

        assert "466 MB" in labels["_hw_download"].configure.call_args.kwargs["text"]
        assert "small" in labels["_hw_model"].configure.call_args.kwargs["text"]
        assert "15.7" in labels["_hw_ram"].configure.call_args.kwargs["text"]
