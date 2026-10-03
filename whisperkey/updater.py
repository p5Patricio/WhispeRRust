"""Verificación de actualizaciones desde GitHub Releases."""

from __future__ import annotations

import hashlib
import logging
import os
import pathlib
import re
import sys
import tempfile
import threading
import time
import tkinter as tk
import webbrowser
from typing import Any, Callable

try:
    import customtkinter as ctk
except ImportError:  # pragma: no cover
    ctk = None  # type: ignore[assignment]

from whisperkey import proc
from whisperkey import theme
from whisperkey.downloads import format_progress
from whisperkey.version import __version__ as VERSION

log = logging.getLogger(__name__)

_REPO = "p5Patricio/WhisperKey"
_API_URL = f"https://api.github.com/repos/{_REPO}/releases/latest"


def check_update() -> tuple[bool, str, str, str]:
    """Consulta GitHub Releases y compara con VERSION.

    Retorna:
        (hay_actualizacion, version_nueva, url, changelog)
    """
    try:
        import requests
    except ImportError as exc:
        raise RuntimeError("requests no está instalado") from exc

    resp = requests.get(_API_URL, timeout=15)
    resp.raise_for_status()
    data: dict[str, Any] = resp.json()

    latest_tag: str = data.get("tag_name", "")
    latest_version = latest_tag.lstrip("v")
    html_url: str = data.get("html_url", "")
    body: str = data.get("body", "Sin notas de la versión.")

    def _parse(v: str) -> tuple[int, ...]:
        parts = v.split(".")
        return tuple(int(p) for p in parts if p.isdigit())

    current = _parse(VERSION)
    latest = _parse(latest_version)

    length = max(len(current), len(latest))
    current = current + (0,) * (length - len(current))
    latest = latest + (0,) * (length - len(latest))

    is_newer = latest > current
    return is_newer, latest_version, html_url, body


def _get_release_assets() -> list[dict[str, Any]]:
    """Fetch release assets from GitHub API."""
    try:
        import requests
    except ImportError:
        return []

    try:
        resp = requests.get(_API_URL, timeout=15)
        resp.raise_for_status()
        data: dict[str, Any] = resp.json()
        return data.get("assets", [])
    except Exception as exc:
        log.error("Failed to fetch release assets: %s", exc)
        return []


def select_release_assets(assets: list[dict[str, Any]]) -> tuple[str, str]:
    """Pick the installer and its checksum file from a release's assets.

    Returns:
        (installer_url, checksum_url) — either may be empty when not found.
    """
    exes = [a for a in assets if a.get("name", "").lower().endswith(".exe")]
    installer = next((a for a in exes if "setup" in a["name"].lower()), exes[0] if exes else None)

    sums = [a for a in assets if a.get("name", "").lower().endswith(".sha256")]
    checksum = None
    if installer is not None:
        checksum = next(
            (a for a in sums if a["name"].lower().startswith(installer["name"].lower())), None
        )
    if checksum is None and sums:
        checksum = sums[0]

    return (
        installer.get("browser_download_url", "") if installer else "",
        checksum.get("browser_download_url", "") if checksum else "",
    )


_SHA256_HEX = re.compile(r"[0-9a-fA-F]{64}")


def parse_sha256(text: str) -> str | None:
    """Extract a SHA-256 digest from a checksum file, normalized to lowercase.

    Accepts a bare digest as well as the ``<hash>  <filename>`` and
    ``<hash> *<filename>`` forms written by ``sha256sum``, in any letter case.
    Returns None when the first line does not start with a 64-digit hex string.
    """
    for line in (text or "").lstrip("\ufeff").splitlines():
        line = line.strip()
        if not line:
            continue
        token = line.split(maxsplit=1)[0]
        return token.lower() if _SHA256_HEX.fullmatch(token) else None
    return None


def _get_installer_url_and_hash() -> tuple[str, str]:
    """Get installer download URL and SHA256 hash from release assets.

    Returns:
        (download_url, sha256_hash) — the hash is empty if the release has no
        usable checksum file.
    """
    download_url, sha_url = select_release_assets(_get_release_assets())
    sha256_hash = ""

    if sha_url:
        try:
            import requests

            resp = requests.get(sha_url, timeout=15)
            resp.raise_for_status()
            sha256_hash = parse_sha256(resp.text) or ""
            if not sha256_hash:
                log.error("The checksum file does not contain a SHA256 digest")
        except Exception as exc:
            log.error("Failed to fetch SHA256 file: %s", exc)

    return download_url, sha256_hash


_PROGRESS_MIN_INTERVAL_S = 0.1


def download_installer(
    url: str,
    dest: pathlib.Path,
    on_progress: Callable[[int, int], None] | None = None,
    cancel: threading.Event | None = None,
) -> bool:
    """Download installer from URL to dest path.

    Streams into ``<dest>.part`` and only renames it on success, so a cut
    connection or a cancel never leaves something that looks like an installer.
    *on_progress* receives (bytes_done, bytes_total) at a throttled rate.
    """
    try:
        import requests
    except ImportError as exc:
        log.error("requests not installed: %s", exc)
        return False

    part = dest.with_name(dest.name + ".part")
    try:
        response = requests.get(url, stream=True, timeout=30)
        response.raise_for_status()

        total_size = int(response.headers.get("content-length", 0))
        downloaded = 0
        last_report = 0.0

        with open(part, "wb") as f:
            for chunk in response.iter_content(chunk_size=8192):
                if cancel is not None and cancel.is_set():
                    raise InterruptedError("download cancelled")
                if chunk:
                    f.write(chunk)
                    downloaded += len(chunk)
                    now = time.monotonic()
                    if on_progress is not None and now - last_report >= _PROGRESS_MIN_INTERVAL_S:
                        last_report = now
                        on_progress(downloaded, total_size)

        os.replace(part, dest)
        if on_progress is not None:
            on_progress(downloaded, total_size)
        log.info("Download completed: %s", dest)
        return True
    except Exception as exc:
        log.error("Download failed: %s", exc)
        try:
            part.unlink(missing_ok=True)
        except OSError:
            pass
        return False


def verify_sha256(filepath: pathlib.Path, expected_hash: str) -> bool:
    """Verify SHA256 hash of downloaded file.

    *expected_hash* may be a bare digest or a ``<hash>  <filename>`` line, in
    any letter case.
    """
    expected = parse_sha256(expected_hash)
    if expected is None:
        log.error("Expected SHA256 is not a valid digest: %r", expected_hash)
        return False
    try:
        sha256_hash = hashlib.sha256()
        with open(filepath, "rb") as f:
            for chunk in iter(lambda: f.read(65536), b""):
                sha256_hash.update(chunk)

        actual_hash = sha256_hash.hexdigest()
        if actual_hash == expected:
            log.info("SHA256 verification passed")
            return True
        else:
            log.error("SHA256 mismatch: expected %s, got %s", expected, actual_hash)
            return False
    except Exception as exc:
        log.error("SHA256 verification failed: %s", exc)
        return False


def build_install_command(
    installer_path: pathlib.Path, install_dir: pathlib.Path | None = None
) -> list[str]:
    """Argument list for the silent Inno Setup run.

    ``/DIR=`` is a single argument with no embedded quotes: Windows quoting of a
    list argument already wraps a value containing spaces, and hand-added quotes
    came out doubled and mangled for paths such as ``C:/Program Files/...``.
    """
    cmd = [str(installer_path), "/SILENT"]
    if install_dir is not None:
        cmd.append(f"/DIR={install_dir}")
    cmd.append("/CLOSEAPPLICATIONS")
    return cmd


def launch_silent_install(installer_path: pathlib.Path) -> bool:
    """Launch installer with silent flags and exit app."""
    try:
        # Only a packaged build lives in its own install folder; from a dev
        # checkout sys.executable is the venv's python.exe.
        install_dir = pathlib.Path(sys.executable).parent if getattr(sys, "frozen", False) else None
        cmd = build_install_command(installer_path, install_dir)

        log.info("Launching silent install: %s", " ".join(cmd))
        proc.popen(cmd)

        log.info("Exiting app for update...")
        sys.exit(0)
        return True
    except Exception as exc:
        log.error("Failed to launch installer: %s", exc)
        return False


# Outcomes of `download_and_verify`.
OUTCOME_OK = "ok"
OUTCOME_NO_INSTALLER = "no_installer"
OUTCOME_NO_CHECKSUM = "no_checksum"
OUTCOME_DOWNLOAD_FAILED = "download_failed"
OUTCOME_MISMATCH = "checksum_mismatch"
OUTCOME_CANCELLED = "cancelled"

# What the dialog tells the user for each outcome that does not install.
OUTCOME_MESSAGES: dict[str, str] = {
    OUTCOME_NO_INSTALLER: (
        "No se encontró el instalador para actualizar automáticamente. "
        "Abrimos la página de WhisperKey para que la descargues."
    ),
    OUTCOME_NO_CHECKSUM: (
        "No se pudo comprobar que la descarga sea segura, así que no se "
        "instaló. Abrimos la página de WhisperKey para que la descargues."
    ),
    OUTCOME_MISMATCH: (
        "La descarga no pasó la verificación de seguridad y no se instaló. "
        "Abrimos la página de WhisperKey para que la descargues."
    ),
    OUTCOME_DOWNLOAD_FAILED: (
        "No se pudo descargar la actualización. Puedes descargarla desde la "
        "página de WhisperKey."
    ),
}
# Outcomes after which the releases page is opened for the user.
_OPEN_PAGE_OUTCOMES = {OUTCOME_NO_INSTALLER, OUTCOME_NO_CHECKSUM, OUTCOME_MISMATCH}


def download_and_verify(
    installer_url: str,
    expected_hash: str,
    dest: pathlib.Path,
    on_progress: Callable[[int, int], None] | None = None,
    on_verifying: Callable[[], None] | None = None,
    cancel: threading.Event | None = None,
) -> str:
    """Download the installer and check it; return one of the OUTCOME_* values.

    The installer is only ever reported as OUTCOME_OK after its SHA256 matched a
    checksum published with the release. Without that checksum nothing is
    downloaded at all: running an unverified executable is not an option.
    """
    if not installer_url:
        return OUTCOME_NO_INSTALLER
    if parse_sha256(expected_hash) is None:
        return OUTCOME_NO_CHECKSUM

    if not download_installer(installer_url, dest, on_progress, cancel):
        return OUTCOME_CANCELLED if cancel is not None and cancel.is_set() else OUTCOME_DOWNLOAD_FAILED

    if on_verifying is not None:
        on_verifying()
    if not verify_sha256(dest, expected_hash):
        try:
            dest.unlink(missing_ok=True)
        except OSError:
            pass
        return OUTCOME_MISMATCH
    return OUTCOME_OK


def show_update_dialog(
    root: tk.Tk | None,
    version: str,
    url: str,
    changelog: str = "",
) -> None:
    """Show the update dialog. MAIN THREAD ONLY.

    Not modal and closable with "Más tarde". The download runs on a worker
    thread that reports back through ``after``, so the UI never freezes.
    """
    if ctk is None:
        log.warning("customtkinter no disponible; no se puede mostrar diálogo de actualización")
        return

    dialog = ctk.CTkToplevel(root)
    dialog.title("Actualización disponible")
    dialog.geometry("450x380")
    dialog.resizable(False, False)
    dialog.attributes("-topmost", True)

    cancel = threading.Event()
    closed = False

    def _close() -> None:
        nonlocal closed
        closed = True
        cancel.set()
        dialog.destroy()

    dialog.protocol("WM_DELETE_WINDOW", _close)

    if root is not None:
        dialog.transient(root)

    ctk.CTkLabel(
        dialog,
        text=f"Hay una nueva versión de WhisperKey ({version})",
        font=ctk.CTkFont(size=16, weight="bold"),
        wraplength=410,
    ).pack(pady=(15, 5))
    ctk.CTkLabel(dialog, text=f"Versión actual: {VERSION}", font=ctk.CTkFont(size=12)).pack(pady=2)

    textbox = ctk.CTkTextbox(dialog, width=400, height=100)
    textbox.pack(padx=10, pady=10)
    textbox.insert("0.0", changelog or "Sin notas de la versión.")
    textbox.configure(state="disabled")

    progress_label = ctk.CTkLabel(dialog, text="", wraplength=410)
    progress_label.pack(pady=5)

    btn_frame = ctk.CTkFrame(dialog, fg_color="transparent")
    btn_frame.pack(pady=10)

    def _ui(fn: Callable[[], None]) -> None:
        """Run *fn* on the Tk thread; a no-op if the dialog is already gone."""
        try:
            dialog.after(0, lambda: None if closed else fn())
        except Exception:
            pass

    def _set_text(text: str, error: bool = False) -> None:
        progress_label.configure(
            text=text, text_color=theme.DANGER if error else theme.TEXT_MUTED
        )

    def _on_progress(done: int, total: int) -> None:  # download thread
        _ui(lambda: _set_text(f"Descargando la actualización: {format_progress(done, total)}"))

    def _finish(outcome: str, installer_path: pathlib.Path) -> None:  # Tk thread
        if outcome == OUTCOME_OK:
            _set_text("Iniciando la instalación...")
            dialog.update_idletasks()
            if not launch_silent_install(installer_path):
                _set_text(
                    "No se pudo iniciar la instalación. Puedes descargar la "
                    "actualización desde la página de WhisperKey.",
                    error=True,
                )
                update_button.configure(state="normal")
            return
        if outcome == OUTCOME_CANCELLED:
            return
        _set_text(OUTCOME_MESSAGES[outcome], error=True)
        update_button.configure(state="normal")
        if outcome in _OPEN_PAGE_OUTCOMES:
            webbrowser.open(url)

    def _worker() -> None:  # download thread
        installer_path = pathlib.Path(tempfile.gettempdir()) / "WhisperKey-Setup.exe"
        try:
            installer_url, expected_hash = _get_installer_url_and_hash()
            outcome = download_and_verify(
                installer_url,
                expected_hash,
                installer_path,
                on_progress=_on_progress,
                on_verifying=lambda: _ui(lambda: _set_text("Verificando la descarga...")),
                cancel=cancel,
            )
        except Exception:
            log.exception("Update failed unexpectedly")
            outcome = OUTCOME_DOWNLOAD_FAILED
        _ui(lambda: _finish(outcome, installer_path))

    def _on_update_now() -> None:
        update_button.configure(state="disabled")
        _set_text("Buscando la actualización...")
        threading.Thread(target=_worker, daemon=True, name="updater").start()

    def _download_manual() -> None:
        webbrowser.open(url)
        _close()

    update_button = ctk.CTkButton(
        btn_frame, text="Actualizar ahora", command=_on_update_now, width=200
    )
    update_button.pack(pady=5)
    ctk.CTkButton(
        btn_frame,
        text="Descargar manualmente",
        command=_download_manual,
        width=200,
        fg_color="transparent",
        hover_color=theme.BG_HOVER,
        text_color=theme.TEXT_MUTED,
        border_width=1,
        border_color=theme.BORDER,
    ).pack(pady=2)
    ctk.CTkButton(
        btn_frame,
        text="Más tarde",
        command=_close,
        width=200,
        fg_color="transparent",
        hover_color=theme.BG_HOVER,
        text_color=theme.TEXT_MUTED,
    ).pack(pady=2)
