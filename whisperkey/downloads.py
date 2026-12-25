"""Download sizes and the plain-language text that announces them.

Single source of truth for "how big is this download": the onboarding summary
and the splash progress both read from here, so the figures never disagree.
Pure functions only, no Tk and no network, so they stay trivially testable.
"""

from __future__ import annotations

# Approximate size in MB of each ggml-<name>.bin fetched from MODEL_BASE_URL
# (the full-precision files, not quantized variants).
MODEL_DOWNLOAD_MB: dict[str, int] = {
    "tiny": 75,
    "base": 142,
    "small": 466,
    "medium": 1500,
    "large-v1": 3100,
    "large-v2": 3100,
    "large-v3": 3100,
    "large-v3-turbo": 1600,
}

# GPU build of the engine, fetched only when an NVIDIA graphics card is used.
# The CPU engine ships inside the installer, so it adds nothing here.
CUDA_ENGINE_DOWNLOAD_MB = 670

_MB = 1024 * 1024


def model_download_mb(name: str) -> int | None:
    """Approximate download size of model *name*, or None when unknown."""
    return MODEL_DOWNLOAD_MB.get(name)


def _decimal_comma(value: float) -> str:
    return f"{value:.1f}".replace(".", ",")


def format_size_mb(mb: float) -> str:
    """Human size from megabytes: ``466 MB`` below 1 GB, ``1,5 GB`` above."""
    if mb >= 1024:
        return f"{_decimal_comma(mb / 1024)} GB"
    return f"{round(mb)} MB"


def format_progress(done_bytes: int, total_bytes: int) -> str:
    """``123 de 466 MB`` (or ``0,4 de 1,5 GB``), both ends in the same unit."""
    if total_bytes <= 0:
        return format_size_mb(done_bytes / _MB)
    total_mb = total_bytes / _MB
    done_mb = done_bytes / _MB
    if total_mb >= 1024:
        return f"{_decimal_comma(done_mb / 1024)} de {_decimal_comma(total_mb / 1024)} GB"
    return f"{round(done_mb)} de {round(total_mb)} MB"


def is_engine_download(desc: str) -> bool:
    """True when a download description names the speech engine, not a model."""
    return desc.lower().startswith("motor")


def download_status_text(desc: str, done_bytes: int, total_bytes: int) -> str:
    """Splash text for a download in progress (two lines: the 400 px window is narrow)."""
    what = "motor de voz" if is_engine_download(desc) else "modelo de voz"
    progress = format_progress(done_bytes, total_bytes)
    if total_bytes > 0:
        pct = min(100, done_bytes / total_bytes * 100)
        return f"Descargando {what}\n{progress} ({pct:.0f}%)"
    return f"Descargando {what}\n{progress}"


def download_summary(
    model: str,
    *,
    model_present: bool = False,
    needs_gpu_engine: bool = False,
) -> str:
    """What the first start will download, how big, and that internet is needed.

    Tells the user before it happens, so a long wait on a slow connection is not
    a surprise and a missing connection is not a mystery.
    """
    parts: list[str] = []
    total_mb = 0

    model_mb = model_download_mb(model)
    if model_present:
        parts.append(f"El modelo de voz «{model}» ya está en tu equipo.")
    elif model_mb is not None:
        total_mb += model_mb
        parts.append(
            f"Se descargará el modelo de voz «{model}» "
            f"(unos {format_size_mb(model_mb)})."
        )
    else:
        parts.append(f"Se descargará el modelo de voz «{model}».")

    if needs_gpu_engine:
        total_mb += CUDA_ENGINE_DOWNLOAD_MB
        parts.append(
            "Como tu equipo tiene una placa de video NVIDIA, también se "
            f"descargará un motor más rápido (unos {format_size_mb(CUDA_ENGINE_DOWNLOAD_MB)})."
        )

    if model_present and not needs_gpu_engine:
        parts.append("No necesitas conexión a internet para empezar.")
        return " ".join(parts)

    if total_mb:
        parts.append(f"Total aproximado: {format_size_mb(total_mb)}.")
    parts.append("Necesitas conexión a internet solo esta primera vez.")
    return " ".join(parts)
