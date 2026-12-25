"""Rigorous tests for the update checker."""

from __future__ import annotations

import hashlib
import pathlib
import subprocess
import sys
import threading
from types import SimpleNamespace
from unittest.mock import MagicMock

import pytest

from whisperkey import updater


@pytest.fixture
def mock_requests(monkeypatch: pytest.MonkeyPatch):
    """Mock requests.get and return a configurable response."""
    call_log: list[dict[str, object]] = []

    def fake_get(url: str, timeout: float = 15, **kwargs: object) -> MagicMock:
        call_log.append({"url": url, "timeout": timeout})
        response = MagicMock()
        response.raise_for_status = MagicMock()
        response.json.return_value = {
            "tag_name": "v1.2.0",
            "html_url": "https://github.com/example/release",
            "body": "New features!",
        }
        return response

    monkeypatch.setattr("requests.get", fake_get)
    return call_log


class TestCheckUpdate:
    def test_update_available_when_newer(self, mock_requests: list) -> None:
        monkeypatch = pytest.MonkeyPatch()
        with monkeypatch.context() as m:
            m.setattr(updater, "VERSION", "1.0.0")
            is_newer, version, url, changelog = updater.check_update()
            assert is_newer is True
            assert version == "1.2.0"
            assert url == "https://github.com/example/release"
            assert changelog == "New features!"

    def test_no_update_when_current_is_newer(self, mock_requests: list) -> None:
        with pytest.MonkeyPatch().context() as m:
            m.setattr(updater, "VERSION", "2.0.0")
            is_newer, version, _, _ = updater.check_update()
            assert is_newer is False
            assert version == "1.2.0"

    def test_no_update_when_same_version(self, mock_requests: list) -> None:
        with pytest.MonkeyPatch().context() as m:
            m.setattr(updater, "VERSION", "1.2.0")
            is_newer, version, _, _ = updater.check_update()
            assert is_newer is False
            assert version == "1.2.0"

    def test_update_when_major_behind(self, mock_requests: list) -> None:
        with pytest.MonkeyPatch().context() as m:
            m.setattr(updater, "VERSION", "0.9.5")
            is_newer, version, _, _ = updater.check_update()
            assert is_newer is True
            assert version == "1.2.0"

    def test_api_url_is_correct(self, mock_requests: list) -> None:
        updater.check_update()
        assert mock_requests[0]["url"] == updater._API_URL
        assert mock_requests[0]["timeout"] == 15

    def test_check_update_raises_when_requests_missing(self, mock_requests: list) -> None:
        with pytest.MonkeyPatch().context() as m:
            m.delattr("requests.get", raising=False)

            def fake_import(name: str, *args: object, **kwargs: object) -> object:
                if name == "requests":
                    raise ImportError("No module named requests")
                return __builtins__["__import__"](name, *args, **kwargs)

            m.setattr("builtins.__import__", fake_import)
            with pytest.raises(RuntimeError):
                updater.check_update()

    def test_parse_ignores_non_numeric_version_parts(self, mock_requests: list) -> None:
        with pytest.MonkeyPatch().context() as m:
            response = MagicMock()
            response.raise_for_status = MagicMock()
            response.json.return_value = {
                "tag_name": "v1.2.0-beta.1",
                "html_url": "",
                "body": "",
            }
            m.setattr("requests.get", lambda *args, **kwargs: response)
            m.setattr(updater, "VERSION", "1.0.0")
            is_newer, version, _, _ = updater.check_update()
            assert is_newer is True
            assert version == "1.2.0-beta.1"

    def test_check_update_propagates_http_error(self, mock_requests: list) -> None:
        def failing_get(url: str, **kwargs: object) -> MagicMock:
            response = MagicMock()
            response.raise_for_status.side_effect = Exception("HTTP 500")
            return response

        with pytest.MonkeyPatch().context() as m:
            m.setattr("requests.get", failing_get)
            with pytest.raises(Exception):
                updater.check_update()


class TestSHA256Verification:
    def test_valid_hash_passes(self, tmp_path: pathlib.Path) -> None:
        test_file = tmp_path / "test.exe"
        test_file.write_bytes(b"test content")
        expected = hashlib.sha256(b"test content").hexdigest()
        assert updater.verify_sha256(test_file, expected) is True

    def test_invalid_hash_fails(self, tmp_path: pathlib.Path) -> None:
        test_file = tmp_path / "test.exe"
        test_file.write_bytes(b"test content")
        assert updater.verify_sha256(test_file, "wrong_hash") is False

    def test_missing_file_returns_false(self, tmp_path: pathlib.Path) -> None:
        missing = tmp_path / "nonexistent.exe"
        assert updater.verify_sha256(missing, "any_hash") is False

    def test_empty_file_hashes_correctly(self, tmp_path: pathlib.Path) -> None:
        test_file = tmp_path / "empty.exe"
        test_file.write_bytes(b"")
        expected = hashlib.sha256(b"").hexdigest()
        assert updater.verify_sha256(test_file, expected) is True


class TestDownloadInstaller:
    def test_download_failure_returns_false(self, tmp_path: pathlib.Path) -> None:
        with pytest.MonkeyPatch().context() as m:
            m.setattr(
                "requests.get",
                lambda *a, **kw: (_ for _ in ()).throw(Exception("Network error")),
            )
            dest = tmp_path / "installer.exe"
            assert updater.download_installer("http://example.com/installer.exe", dest) is False

    def test_download_success_returns_true(self, tmp_path: pathlib.Path) -> None:
        mock_response = MagicMock()
        mock_response.headers = {"content-length": "12"}
        mock_response.iter_content.return_value = [b"fake_content!!"]
        mock_response.raise_for_status = MagicMock()

        with pytest.MonkeyPatch().context() as m:
            m.setattr("requests.get", lambda *a, **kw: mock_response)
            dest = tmp_path / "installer.exe"
            assert updater.download_installer("http://example.com/installer.exe", dest) is True
            assert dest.exists()
            assert dest.read_bytes() == b"fake_content!!"

    def test_download_http_error_returns_false(self, tmp_path: pathlib.Path) -> None:
        mock_response = MagicMock()
        mock_response.raise_for_status.side_effect = Exception("HTTP 404")

        with pytest.MonkeyPatch().context() as m:
            m.setattr("requests.get", lambda *a, **kw: mock_response)
            dest = tmp_path / "installer.exe"
            assert updater.download_installer("http://example.com/installer.exe", dest) is False


class TestLaunchSilentInstall:
    def test_launch_with_correct_args(self, tmp_path: pathlib.Path) -> None:
        installer = tmp_path / "installer.exe"
        installer.write_bytes(b"fake")

        mock_popen = MagicMock()

        with pytest.MonkeyPatch().context() as m:
            m.setattr("subprocess.Popen", mock_popen)
            m.setattr("sys.exit", lambda code: None)
            result = updater.launch_silent_install(installer)

            assert result is True
            call_args = mock_popen.call_args[0][0]
            assert str(installer) in call_args
            assert "/SILENT" in call_args
            assert "/CLOSEAPPLICATIONS" in call_args

    def test_launch_calls_sys_exit(self, tmp_path: pathlib.Path) -> None:
        installer = tmp_path / "installer.exe"
        installer.write_bytes(b"fake")

        exit_called = []

        def fake_exit(code: int) -> None:
            exit_called.append(code)

        with pytest.MonkeyPatch().context() as m:
            m.setattr("subprocess.Popen", MagicMock())
            m.setattr("sys.exit", fake_exit)
            updater.launch_silent_install(installer)
            assert exit_called == [0]

    def test_launch_failure_returns_false(self, tmp_path: pathlib.Path) -> None:
        installer = tmp_path / "installer.exe"
        installer.write_bytes(b"fake")

        with pytest.MonkeyPatch().context() as m:
            m.setattr(
                "subprocess.Popen",
                lambda *a, **kw: (_ for _ in ()).throw(OSError("Cannot launch")),
            )
            result = updater.launch_silent_install(installer)
            assert result is False


DIGEST = hashlib.sha256(b"installer bytes").hexdigest()


class TestParseSha256:
    @pytest.mark.parametrize(
        "text",
        [
            DIGEST,
            DIGEST.upper(),
            f"{DIGEST}\n",
            f"{DIGEST}  WhisperKey-Setup.exe",
            f"{DIGEST} *WhisperKey-Setup.exe\r\n",
            f"\ufeff{DIGEST}",
            f"\n\n  {DIGEST}  file.exe",
        ],
    )
    def test_accepts_common_formats_in_any_case(self, text: str) -> None:
        assert updater.parse_sha256(text) == DIGEST

    @pytest.mark.parametrize(
        "text",
        ["", "   ", "not a hash", DIGEST[:-1], DIGEST + "0", "z" * 64, "<html>404</html>"],
    )
    def test_rejects_anything_that_is_not_a_digest(self, text: str) -> None:
        assert updater.parse_sha256(text) is None


class TestVerifyIsCaseInsensitiveAndTolerant:
    def _file(self, tmp_path: pathlib.Path) -> pathlib.Path:
        path = tmp_path / "installer.exe"
        path.write_bytes(b"installer bytes")
        return path

    def test_uppercase_expected_hash_passes(self, tmp_path: pathlib.Path) -> None:
        assert updater.verify_sha256(self._file(tmp_path), DIGEST.upper()) is True

    def test_hash_with_filename_passes(self, tmp_path: pathlib.Path) -> None:
        line = f"{DIGEST}  WhisperKey-Setup.exe"
        assert updater.verify_sha256(self._file(tmp_path), line) is True

    def test_other_content_fails(self, tmp_path: pathlib.Path) -> None:
        other = hashlib.sha256(b"tampered").hexdigest()
        assert updater.verify_sha256(self._file(tmp_path), other) is False

    def test_garbage_expected_value_fails(self, tmp_path: pathlib.Path) -> None:
        assert updater.verify_sha256(self._file(tmp_path), "") is False


class TestSelectReleaseAssets:
    ASSETS = [
        {"name": "WhisperKey-Setup.exe.sha256", "browser_download_url": "https://x/s.sha256"},
        {"name": "WhisperKey-Setup.exe", "browser_download_url": "https://x/s.exe"},
        {"name": "notes.txt", "browser_download_url": "https://x/n"},
    ]

    def test_picks_installer_and_matching_checksum(self) -> None:
        assert updater.select_release_assets(self.ASSETS) == ("https://x/s.exe", "https://x/s.sha256")

    def test_release_without_checksum(self) -> None:
        assert updater.select_release_assets(self.ASSETS[1:]) == ("https://x/s.exe", "")

    def test_a_name_that_merely_mentions_sha256_is_not_a_checksum(self) -> None:
        assets = [
            {"name": "WhisperKey-Setup.exe", "browser_download_url": "https://x/s.exe"},
            {"name": "how-to-verify-sha256.txt", "browser_download_url": "https://x/h"},
        ]
        assert updater.select_release_assets(assets) == ("https://x/s.exe", "")

    def test_empty_release(self) -> None:
        assert updater.select_release_assets([]) == ("", "")


class TestInstallerUrlAndHash:
    def _patch(self, monkeypatch, assets, sha_text: str) -> None:
        monkeypatch.setattr(updater, "_get_release_assets", lambda: assets)
        response = MagicMock()
        response.text = sha_text
        monkeypatch.setattr("requests.get", lambda *a, **k: response)

    def test_hash_is_normalized_from_the_checksum_file(self, monkeypatch) -> None:
        self._patch(monkeypatch, TestSelectReleaseAssets.ASSETS, f"{DIGEST.upper()}  WhisperKey-Setup.exe\n")
        assert updater._get_installer_url_and_hash() == ("https://x/s.exe", DIGEST)

    def test_release_without_checksum_has_empty_hash(self, monkeypatch) -> None:
        self._patch(monkeypatch, TestSelectReleaseAssets.ASSETS[1:], "")
        assert updater._get_installer_url_and_hash() == ("https://x/s.exe", "")

    def test_unreadable_checksum_file_has_empty_hash(self, monkeypatch) -> None:
        self._patch(monkeypatch, TestSelectReleaseAssets.ASSETS, "<html>Not Found</html>")
        assert updater._get_installer_url_and_hash()[1] == ""


class TestDownloadAndVerify:
    def test_missing_checksum_downloads_nothing_and_never_installs(
        self, monkeypatch, tmp_path: pathlib.Path
    ) -> None:
        download = MagicMock(return_value=True)
        monkeypatch.setattr(updater, "download_installer", download)

        outcome = updater.download_and_verify("https://x/s.exe", "", tmp_path / "s.exe")

        assert outcome == updater.OUTCOME_NO_CHECKSUM
        download.assert_not_called()

    def test_malformed_checksum_counts_as_missing(self, monkeypatch, tmp_path: pathlib.Path) -> None:
        monkeypatch.setattr(updater, "download_installer", MagicMock(return_value=True))
        outcome = updater.download_and_verify("https://x/s.exe", "garbage", tmp_path / "s.exe")
        assert outcome == updater.OUTCOME_NO_CHECKSUM

    def test_missing_installer(self, tmp_path: pathlib.Path) -> None:
        assert updater.download_and_verify("", DIGEST, tmp_path / "s.exe") == updater.OUTCOME_NO_INSTALLER

    def test_mismatch_removes_the_file(self, monkeypatch, tmp_path: pathlib.Path) -> None:
        dest = tmp_path / "s.exe"

        def fake_download(url, path, on_progress=None, cancel=None) -> bool:
            path.write_bytes(b"tampered")
            return True

        monkeypatch.setattr(updater, "download_installer", fake_download)

        outcome = updater.download_and_verify("https://x/s.exe", DIGEST, dest)

        assert outcome == updater.OUTCOME_MISMATCH
        assert not dest.exists()

    def test_matching_hash_is_ok(self, monkeypatch, tmp_path: pathlib.Path) -> None:
        dest = tmp_path / "s.exe"

        def fake_download(url, path, on_progress=None, cancel=None) -> bool:
            path.write_bytes(b"installer bytes")
            return True

        monkeypatch.setattr(updater, "download_installer", fake_download)
        verifying: list[bool] = []

        outcome = updater.download_and_verify(
            "https://x/s.exe", DIGEST.upper(), dest, on_verifying=lambda: verifying.append(True)
        )

        assert outcome == updater.OUTCOME_OK
        assert verifying == [True]
        assert dest.exists()

    def test_failed_download(self, monkeypatch, tmp_path: pathlib.Path) -> None:
        monkeypatch.setattr(updater, "download_installer", lambda *a, **k: False)
        outcome = updater.download_and_verify("https://x/s.exe", DIGEST, tmp_path / "s.exe")
        assert outcome == updater.OUTCOME_DOWNLOAD_FAILED

    def test_cancelled_download(self, monkeypatch, tmp_path: pathlib.Path) -> None:
        cancel = threading.Event()
        cancel.set()
        monkeypatch.setattr(updater, "download_installer", lambda *a, **k: False)
        outcome = updater.download_and_verify("https://x/s.exe", DIGEST, tmp_path / "s.exe", cancel=cancel)
        assert outcome == updater.OUTCOME_CANCELLED


def _leftovers(directory: pathlib.Path) -> list[str]:
    """Files in *directory*, ignoring the history dir the autouse fixture creates."""
    return [p.name for p in directory.iterdir() if p.name != "whisperkey-home"]


class TestDownloadInstallerStreaming:
    @staticmethod
    def _response(chunks, total: int | None = None) -> MagicMock:
        response = MagicMock()
        response.headers = {"content-length": str(total if total is not None else sum(map(len, chunks)))}
        response.iter_content.return_value = iter(chunks)
        return response

    def test_reports_progress_and_finishes_at_the_total(self, monkeypatch, tmp_path: pathlib.Path) -> None:
        monkeypatch.setattr(updater, "_PROGRESS_MIN_INTERVAL_S", 0.0)
        monkeypatch.setattr("requests.get", lambda *a, **k: self._response([b"a" * 10, b"b" * 10]))
        seen: list[tuple[int, int]] = []

        ok = updater.download_installer("https://x/s.exe", tmp_path / "s.exe", lambda d, t: seen.append((d, t)))

        assert ok is True
        assert seen[-1] == (20, 20)
        assert [d for d, _ in seen] == sorted(d for d, _ in seen)

    def test_cut_connection_leaves_no_partial_file(self, monkeypatch, tmp_path: pathlib.Path) -> None:
        def broken():
            yield b"abc"
            raise ConnectionError("cut")

        response = MagicMock()
        response.headers = {"content-length": "100"}
        response.iter_content.return_value = broken()
        monkeypatch.setattr("requests.get", lambda *a, **k: response)
        dest = tmp_path / "s.exe"

        assert updater.download_installer("https://x/s.exe", dest) is False
        assert _leftovers(tmp_path) == []

    def test_cancel_stops_the_download_and_cleans_up(self, monkeypatch, tmp_path: pathlib.Path) -> None:
        monkeypatch.setattr("requests.get", lambda *a, **k: self._response([b"a", b"b"]))
        cancel = threading.Event()
        cancel.set()
        dest = tmp_path / "s.exe"

        assert updater.download_installer("https://x/s.exe", dest, cancel=cancel) is False
        assert _leftovers(tmp_path) == []


class TestInstallCommand:
    INSTALLER = pathlib.Path("C:/Users/Ana Perez/AppData/Local/Temp/WhisperKey-Setup.exe")
    INSTALL_DIR = pathlib.Path("C:/Program Files/WhisperKey")

    def test_dir_is_one_argument_without_embedded_quotes(self) -> None:
        cmd = updater.build_install_command(self.INSTALLER, self.INSTALL_DIR)
        dir_args = [a for a in cmd if a.startswith("/DIR=")]
        assert dir_args == [f"/DIR={self.INSTALL_DIR}"]
        assert not any('"' in a for a in cmd)

    def test_windows_quotes_the_whole_argument_once(self) -> None:
        cmd = updater.build_install_command(self.INSTALLER, self.INSTALL_DIR)
        line = subprocess.list2cmdline(cmd)
        assert f'"/DIR={self.INSTALL_DIR}"' in line
        assert '""' not in line

    def test_flags_are_present(self) -> None:
        cmd = updater.build_install_command(self.INSTALLER, self.INSTALL_DIR)
        assert cmd[0] == str(self.INSTALLER)
        assert "/SILENT" in cmd and "/CLOSEAPPLICATIONS" in cmd

    def test_without_install_dir_no_dir_flag(self) -> None:
        assert not any(a.startswith("/DIR") for a in updater.build_install_command(self.INSTALLER))

    def test_packaged_build_passes_its_own_folder(self, monkeypatch, tmp_path: pathlib.Path) -> None:
        popen = MagicMock()
        monkeypatch.setattr("subprocess.Popen", popen)
        monkeypatch.setattr("sys.exit", lambda code: None)
        monkeypatch.setattr(sys, "frozen", True, raising=False)
        monkeypatch.setattr(sys, "executable", str(tmp_path / "Program Files" / "WhisperKey.exe"))

        updater.launch_silent_install(tmp_path / "s.exe")

        cmd = popen.call_args[0][0]
        assert f"/DIR={tmp_path / 'Program Files'}" in cmd
        assert not any('"' in a for a in cmd)

    def test_dev_run_never_targets_the_python_folder(self, monkeypatch, tmp_path: pathlib.Path) -> None:
        popen = MagicMock()
        monkeypatch.setattr("subprocess.Popen", popen)
        monkeypatch.setattr("sys.exit", lambda code: None)
        monkeypatch.setattr(sys, "frozen", False, raising=False)

        updater.launch_silent_install(tmp_path / "s.exe")

        assert not any(a.startswith("/DIR") for a in popen.call_args[0][0])


class _SyncThread:
    """Runs the target immediately so the dialog flow is deterministic."""

    def __init__(self, target=None, daemon=None, name=None, args=(), kwargs=None) -> None:
        self._target = target

    def start(self) -> None:
        self._target()


class TestUpdateDialog:
    @pytest.fixture
    def dialog_env(self, monkeypatch):
        ctk = MagicMock()
        dialog = MagicMock()
        dialog.after.side_effect = lambda ms, fn: fn()
        ctk.CTkToplevel.return_value = dialog
        buttons: dict[str, dict] = {}
        labels: list[MagicMock] = []

        def make_button(parent, text="", command=None, **kwargs):
            button = MagicMock()
            buttons[text] = {"command": command, "widget": button}
            return button

        def make_label(parent, text="", **kwargs):
            label = MagicMock()
            label.text = text
            labels.append(label)
            return label

        ctk.CTkButton.side_effect = make_button
        ctk.CTkLabel.side_effect = make_label
        monkeypatch.setattr(updater, "ctk", ctk)
        monkeypatch.setattr(
            updater, "threading", SimpleNamespace(Event=threading.Event, Thread=_SyncThread)
        )
        opened: list[str] = []
        monkeypatch.setattr(updater.webbrowser, "open", opened.append)
        launched: list[pathlib.Path] = []
        monkeypatch.setattr(updater, "launch_silent_install", lambda p: launched.append(p) or True)
        return dialog, buttons, labels, opened, launched

    def _status(self, labels) -> str:
        """Last text written to the progress label."""
        for label in reversed(labels):
            calls = [c.kwargs["text"] for c in label.configure.call_args_list if "text" in c.kwargs]
            if calls:
                return calls[-1]
        return ""

    def test_copy_is_in_spanish_and_offers_later(self, dialog_env) -> None:
        dialog, buttons, labels, _, _ = dialog_env
        updater.show_update_dialog(None, "1.5.0", "https://x/releases", "notes")
        assert set(buttons) == {"Actualizar ahora", "Descargar manualmente", "Más tarde"}
        assert any("Hay una nueva versión de WhisperKey (1.5.0)" in lb.text for lb in labels)

    def test_dialog_can_be_closed_and_cancels_any_download(self, dialog_env) -> None:
        dialog, buttons, _, _, _ = dialog_env
        updater.show_update_dialog(None, "1.5.0", "https://x/releases")
        handler = dialog.protocol.call_args[0][1]

        buttons["Más tarde"]["command"]()

        dialog.destroy.assert_called_once()
        assert handler is not None and handler.__name__ == "_close"

    def test_release_without_checksum_opens_the_page_and_never_installs(
        self, dialog_env, monkeypatch
    ) -> None:
        dialog, buttons, labels, opened, launched = dialog_env
        monkeypatch.setattr(updater, "_get_installer_url_and_hash", lambda: ("https://x/s.exe", ""))
        download = MagicMock()
        monkeypatch.setattr(updater, "download_installer", download)
        updater.show_update_dialog(None, "1.5.0", "https://x/releases")

        buttons["Actualizar ahora"]["command"]()

        assert opened == ["https://x/releases"]
        assert launched == []
        download.assert_not_called()
        assert "no se instaló" in self._status(labels)

    def test_checksum_mismatch_opens_the_page_and_never_installs(self, dialog_env, monkeypatch) -> None:
        dialog, buttons, labels, opened, launched = dialog_env
        monkeypatch.setattr(updater, "_get_installer_url_and_hash", lambda: ("https://x/s.exe", DIGEST))

        def tampered(url, path, on_progress=None, cancel=None) -> bool:
            path.write_bytes(b"tampered")
            return True

        monkeypatch.setattr(updater, "download_installer", tampered)
        updater.show_update_dialog(None, "1.5.0", "https://x/releases")

        buttons["Actualizar ahora"]["command"]()

        assert opened == ["https://x/releases"]
        assert launched == []
        assert "verificación de seguridad" in self._status(labels)

    def test_verified_download_launches_the_installer(self, dialog_env, monkeypatch) -> None:
        dialog, buttons, labels, opened, launched = dialog_env
        monkeypatch.setattr(updater, "_get_installer_url_and_hash", lambda: ("https://x/s.exe", DIGEST))

        def good(url, path, on_progress=None, cancel=None) -> bool:
            path.write_bytes(b"installer bytes")
            return True

        monkeypatch.setattr(updater, "download_installer", good)
        updater.show_update_dialog(None, "1.5.0", "https://x/releases")

        buttons["Actualizar ahora"]["command"]()

        assert len(launched) == 1
        assert opened == []

    def test_failed_download_shows_the_spanish_fallback_message(self, dialog_env, monkeypatch) -> None:
        dialog, buttons, labels, opened, launched = dialog_env
        monkeypatch.setattr(updater, "_get_installer_url_and_hash", lambda: ("https://x/s.exe", DIGEST))
        monkeypatch.setattr(updater, "download_installer", lambda *a, **k: False)
        updater.show_update_dialog(None, "1.5.0", "https://x/releases")

        buttons["Actualizar ahora"]["command"]()

        assert self._status(labels) == (
            "No se pudo descargar la actualización. Puedes descargarla desde la "
            "página de WhisperKey."
        )
        assert launched == []

    def test_download_runs_off_the_ui_thread(self, dialog_env, monkeypatch) -> None:
        """The click handler must hand the work to a thread, not run it inline."""
        dialog, buttons, labels, opened, launched = dialog_env
        started: list[str] = []

        class RecordingThread:
            def __init__(self, target=None, daemon=None, name=None, **kw) -> None:
                started.append(name)

            def start(self) -> None:
                pass  # never runs: if the handler did the work itself it would show

        monkeypatch.setattr(
            updater, "threading", SimpleNamespace(Event=threading.Event, Thread=RecordingThread)
        )
        fetch = MagicMock()
        monkeypatch.setattr(updater, "_get_installer_url_and_hash", fetch)
        updater.show_update_dialog(None, "1.5.0", "https://x/releases")

        buttons["Actualizar ahora"]["command"]()

        assert started == ["updater"]
        fetch.assert_not_called()

    def test_no_english_strings_remain(self, dialog_env) -> None:
        dialog, buttons, labels, _, _ = dialog_env
        updater.show_update_dialog(None, "1.5.0", "https://x/releases")
        texts = list(buttons) + [lb.text for lb in labels]
        joined = " ".join(texts)
        for english in ("Update now", "Download manually", "Downloading", "failed", "Verifying"):
            assert english not in joined
        for message in updater.OUTCOME_MESSAGES.values():
            assert "failed" not in message.lower()
