"""Jerarquía de excepciones propias de WhisperKey."""

from __future__ import annotations

from dataclasses import dataclass


class WhisperKeyError(Exception):
    """Excepción base para todos los errores de WhisperKey."""


class ModelLoadError(WhisperKeyError):
    """Error al cargar el modelo de Whisper."""


class TranscriptionError(WhisperKeyError):
    """Error durante la transcripción de audio."""


class AudioDeviceError(WhisperKeyError):
    """Error relacionado con el dispositivo de audio."""


class InjectionError(WhisperKeyError):
    """Error al inyectar texto en la aplicación activa."""


class UnsupportedPlatformError(WhisperKeyError):
    """Plataforma no soportada."""


class IncompleteDownloadError(WhisperKeyError, IOError):
    """La descarga terminó antes de recibir todos los bytes anunciados.

    Es un corte de la conexión, no un problema del disco, aunque IOError sea
    OSError: por eso se distingue en `classify_load_error`.
    """


@dataclass(frozen=True)
class LoadFailure:
    """Why the model could not be loaded, in words a non-technical user can act on.

    The raw exception never reaches the user; it stays in the log.
    """

    kind: str  # "network" | "disk" | "other"
    message: str  # persistent dialog
    overlay: str  # short text for the on-screen pill
    tray: str  # tray tooltip (Windows truncates it at 128 characters)


_LOAD_FAILURES = {
    "network": LoadFailure(
        kind="network",
        message=(
            "No se pudo descargar el modelo de voz. Revisa tu conexión a "
            "internet y vuelve a intentarlo."
        ),
        overlay="Sin conexión: no se pudo descargar el modelo",
        tray="Sin conexión: no se pudo descargar el modelo",
    ),
    "disk": LoadFailure(
        kind="disk",
        message=(
            "No se pudo guardar el modelo de voz en tu equipo. Revisa que "
            "haya espacio libre en el disco y que WhisperKey pueda escribir "
            "en tu carpeta de usuario."
        ),
        overlay="No se pudo guardar el modelo en el disco",
        tray="No se pudo guardar el modelo en el disco",
    ),
    "other": LoadFailure(
        kind="other",
        message=(
            "No se pudo cargar el modelo de voz. Vuelve a intentarlo; si el "
            "problema sigue, cierra y abre WhisperKey de nuevo."
        ),
        overlay="No se pudo cargar el modelo de voz",
        tray="No se pudo cargar el modelo de voz",
    ),
}


def _exception_chain(exc: BaseException) -> list[BaseException]:
    """*exc* plus everything it was raised from, outermost first."""
    chain: list[BaseException] = []
    seen: set[int] = set()
    current: BaseException | None = exc
    while current is not None and id(current) not in seen and len(chain) < 10:
        chain.append(current)
        seen.add(id(current))
        current = current.__cause__ or current.__context__
    return chain


def classify_load_error(exc: BaseException) -> LoadFailure:
    """Map a model/engine load failure to a user-facing `LoadFailure`.

    The loader wraps what really happened (``ModelLoadError`` from
    ``RuntimeError`` from ``ConnectionError``...), so the whole chain is
    inspected. ``requests`` exceptions are IOError subclasses, so network must
    be checked before the generic OSError (disk/permission) test.
    """
    import requests

    chain = _exception_chain(exc)
    if any(
        isinstance(e, (requests.RequestException, IncompleteDownloadError))
        for e in chain
    ):
        return _LOAD_FAILURES["network"]
    # A missing engine executable is a FileNotFoundError, but it says nothing
    # about free space or permissions, so it falls through to the generic message.
    if any(isinstance(e, OSError) and not isinstance(e, FileNotFoundError) for e in chain):
        return _LOAD_FAILURES["disk"]
    return _LOAD_FAILURES["other"]
