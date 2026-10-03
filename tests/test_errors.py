"""Classification of load failures into messages a non-technical user can act on."""

from __future__ import annotations

import errno

import pytest
import requests

from whisperkey.errors import (
    IncompleteDownloadError,
    ModelLoadError,
    classify_load_error,
)


class TestClassifyLoadError:
    @pytest.mark.parametrize(
        "exc",
        [
            requests.ConnectionError("dns"),
            requests.Timeout("slow"),
            requests.HTTPError("404"),
            IncompleteDownloadError("descarga incompleta: 1 de 2 bytes"),
        ],
    )
    def test_network_failures(self, exc: Exception) -> None:
        assert classify_load_error(exc).kind == "network"

    @pytest.mark.parametrize(
        "exc",
        [
            PermissionError("denied"),
            OSError(errno.ENOSPC, "No space left on device"),
        ],
    )
    def test_disk_and_permission_failures(self, exc: Exception) -> None:
        assert classify_load_error(exc).kind == "disk"

    @pytest.mark.parametrize(
        "exc",
        [RuntimeError("boom"), FileNotFoundError("whisper-server.exe"), ValueError("x")],
    )
    def test_everything_else_is_generic(self, exc: Exception) -> None:
        assert classify_load_error(exc).kind == "other"

    def test_requests_errors_are_not_mistaken_for_disk_errors(self) -> None:
        # requests.RequestException subclasses IOError (== OSError).
        assert isinstance(requests.ConnectionError("x"), OSError)
        assert classify_load_error(requests.ConnectionError("x")).kind == "network"

    def test_wrapped_causes_are_inspected(self) -> None:
        try:
            try:
                raise requests.ConnectionError("offline")
            except requests.ConnectionError as inner:
                raise RuntimeError("No se pudo descargar tras 3 intentos") from inner
        except RuntimeError as middle:
            wrapped = ModelLoadError("Error al cargar el motor")
            wrapped.__cause__ = middle

        assert classify_load_error(wrapped).kind == "network"

    def test_user_text_never_exposes_the_raw_exception(self) -> None:
        failure = classify_load_error(RuntimeError("Traceback C:\\secret\\path"))
        for text in (failure.message, failure.overlay, failure.tray):
            assert "Traceback" not in text
            assert "secret" not in text

    @pytest.mark.parametrize("kind", ["network", "disk", "other"])
    def test_tray_text_fits_the_windows_tooltip(self, kind: str) -> None:
        exc = {
            "network": requests.ConnectionError("x"),
            "disk": PermissionError("x"),
            "other": RuntimeError("x"),
        }[kind]
        failure = classify_load_error(exc)
        title = f"WhisperKey \u2014 {failure.tray}. Clic derecho: Reintentar carga"
        assert len(title) <= 128

    def test_network_message_tells_the_user_what_to_do(self) -> None:
        message = classify_load_error(requests.Timeout("x")).message
        assert "conexión a internet" in message
