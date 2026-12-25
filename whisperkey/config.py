"""Carga y validación de configuración desde config.toml."""

from __future__ import annotations

import copy
import datetime
import logging
import os
import pathlib
import tempfile
import tomllib

log = logging.getLogger(__name__)

DEFAULTS = {
    "app": {
        "first_run": True,
    },
    "model": {
        "name": "auto",
        "device": "auto",
    },
    "audio": {
        "sample_rate": 16000,
        "channels": 1,
        "dtype": "float32",
        "queue_maxsize": 100,
        "notification_sounds": True,
        "device": "",
    },
    "hotkeys": {
        "ptt": "f9",
        "toggle": "f10",
        "load_model_key": "",
        "cancel": "esc",
    },
    "overlay": {
        "enabled": True,
        "position": "bottom-right",
        "opacity": 0.85,
        "font_size": 14,
    },
    "transcription": {
        "language": "",
        "prompt": "Nota técnica. Testing code, PRs, backend logs. Spanglish mode.",
        "min_duration": 0.3,
        "max_duration": 600.0,
        "threads": 0,
        "beam_size": 5,
        "suppress_non_speech": True,
        "vad": False,
    },
}

VALID_MODEL_NAMES = (
    "auto", "tiny", "base", "small", "medium",
    "large-v1", "large-v2", "large-v3", "large-v3-turbo",
)

DEFAULT_TOML_CONTENT = """\
# WhisperKey — Configuración
# Editá este archivo para personalizar la herramienta.
# Los cambios se aplican al reiniciar la aplicación.

[model]
# Modelo de Whisper. Opciones: auto, tiny, base, small, medium, large-v2, large-v3
# "auto" elige según tu hardware. Para Spanglish, "small" o superior.
name = "auto"
# Motor a usar: "auto" detecta GPU NVIDIA; "cuda" fuerza GPU; "cpu" fuerza CPU.
# Si CUDA falla, la app cae automáticamente a CPU.
device = "auto"

[audio]
# Frecuencia de muestreo en Hz. No cambiar salvo que tengas problemas de audio.
sample_rate = 16000
# Canales de audio (1 = mono, recomendado)
channels = 1
# Tipo de dato del audio interno
dtype = "float32"
# Tamaño máximo de la cola de audio; los chunks más viejos se descartan cuando se llena
queue_maxsize = 100
# Sonidos de notificación para inicio/parada/errores/listo
notification_sounds = true
# Micrófono a usar; vacío = dispositivo predeterminado del sistema
device = ""

[hotkeys]
# Tecla para Push-to-Talk (mantener presionada mientras hablás)
# Opciones comunes: "caps_lock", "f9", "f10", "f11", "f12", "scroll_lock"
ptt = "f9"
# Tecla para Toggle (presionar para iniciar grabación, volver a presionar para detener)
# Opciones comunes: "f10", "f11", "f12", "scroll_lock", "pause"
toggle = "f10"
# (Opcional) Tecla para cargar/descargar el modelo manualmente. Dejar vacío para desactivar.
load_model_key = ""
# Tecla para descartar el dictado en curso sin transcribirlo.
# Sólo actúa mientras se está grabando. Dejar vacío para desactivar.
cancel = "esc"

[overlay]
# Mostrar indicador visual de grabación en pantalla
enabled = true
# Posición del indicador. Opciones: "bottom-right", "bottom-left", "top-right", "top-left"
position = "bottom-right"
# Opacidad del indicador (0.1 = casi invisible, 1.0 = sólido)
opacity = 0.85
# Tamaño de la fuente del indicador
font_size = 14

[app]
# Indica si es la primera vez que se ejecuta la aplicación.
first_run = true

[transcription]
# Idioma de transcripción. "" = detección automática (recomendado para Spanglish)
language = ""
# Prompt para guiar la transcripción bilingüe
prompt = "Nota técnica. Testing code, PRs, backend logs. Spanglish mode."
# Mínimo de segundos de audio para transcribir (evita transcribir ruido)
min_duration = 0.3
# Máximo de segundos por grabación; al alcanzarlo se corta y transcribe.
max_duration = 600.0
# Hilos de CPU para la transcripción. 0 = automático (deja 2 núcleos libres
# para la captura de audio; usar todos los núcleos corta palabras).
threads = 0
# Tamaño del beam search. 1 = greedy (más rápido, menos preciso).
beam_size = 5
# Suprimir tokens de no-habla (música, aplausos, ruido) en el decoder.
suppress_non_speech = true
# Detección de voz (VAD) para recortar silencio antes de transcribir.
# Descarga un modelo Silero de ~0.9 MB la primera vez que se activa.
vad = false
"""


def _deep_merge(base: dict, override: dict) -> dict:
    """Merge override into base recursively. Override wins on conflicts."""
    result = copy.deepcopy(base)
    for k, v in override.items():
        if k in result and isinstance(result[k], dict) and isinstance(v, dict):
            result[k] = _deep_merge(result[k], v)
        else:
            result[k] = v
    return result


def _validate(config: dict) -> None:
    """Raise ValueError on invalid config values."""

    model_name = config["model"]["name"]
    if model_name not in VALID_MODEL_NAMES:
        raise ValueError(
            f"model.name debe ser uno de {VALID_MODEL_NAMES}, se recibió: '{model_name}'"
        )

    valid_devices = ("auto", "cuda", "cpu")
    if str(config["model"]["device"]).lower() not in valid_devices:
        raise ValueError(
            f"model.device debe ser uno de {valid_devices}, "
            f"se recibió: '{config['model']['device']}'"
        )

    channels = config["audio"]["channels"]
    if not isinstance(channels, int) or channels < 1 or channels > 2:
        raise ValueError(f"audio.channels debe ser 1 o 2, se recibió: {channels}")

    sample_rate = config["audio"]["sample_rate"]
    if not isinstance(sample_rate, int) or sample_rate < 8000:
        raise ValueError(
            f"audio.sample_rate debe ser un entero >= 8000, se recibió: {sample_rate}"
        )

    queue_maxsize = config["audio"].get("queue_maxsize", 0)
    if not isinstance(queue_maxsize, int) or queue_maxsize < 0:
        raise ValueError(
            f"audio.queue_maxsize debe ser un entero >= 0, se recibió: {queue_maxsize}"
        )

    tcfg = config["transcription"]

    min_duration = tcfg["min_duration"]
    if not isinstance(min_duration, (int, float)) or min_duration <= 0:
        raise ValueError(
            f"transcription.min_duration debe ser > 0, se recibió: {min_duration}"
        )

    threads = tcfg.get("threads", 0)
    if not isinstance(threads, int) or threads < 0:
        raise ValueError(
            f"transcription.threads debe ser un entero >= 0 (0 = automático), "
            f"se recibió: {threads}"
        )

    beam_size = tcfg.get("beam_size", 5)
    if not isinstance(beam_size, int) or beam_size < 1:
        raise ValueError(
            f"transcription.beam_size debe ser un entero >= 1, se recibió: {beam_size}"
        )

    language = tcfg.get("language", "")
    if not isinstance(language, str):
        raise ValueError("transcription.language debe ser un string ('' = automático)")

    valid_positions = ("bottom-right", "bottom-left", "top-right", "top-left")
    if config["overlay"]["position"] not in valid_positions:
        raise ValueError(f"overlay.position debe ser uno de {valid_positions}")

    opacity = config["overlay"]["opacity"]
    if not (0.1 <= opacity <= 1.0):
        raise ValueError(
            f"overlay.opacity debe estar entre 0.1 y 1.0, se recibió: {opacity}"
        )

    _validate_hotkeys(config["hotkeys"])


def _validate_hotkeys(hotkeys: dict) -> None:
    """Reject hotkeys that the listener could not resolve at startup.

    Only a single key per hotkey is supported: the listener matches one key
    event, so a list such as ["ctrl", "alt", "d"] would silently trigger on
    its first element alone.
    """
    # Imported lazily: pulls in pynput, which config must not require to load.
    from whisperkey.hotkeys import resolve_key

    def _check(name: str, value, allow_empty: bool, allow_list: bool = False) -> None:
        if allow_list and isinstance(value, list):
            if not value:
                raise ValueError(f"hotkeys.{name} no puede ser una lista vacía")
            if len(value) > 1:
                raise ValueError(
                    f"hotkeys.{name} sólo admite una tecla; las combinaciones "
                    f"no están soportadas, se recibió: {value}"
                )
            value = value[0]
        if not isinstance(value, str):
            raise ValueError(f"hotkeys.{name} debe ser un string")
        if not value.strip():
            if allow_empty:
                return
            raise ValueError(f"hotkeys.{name} debe ser un string no vacío")
        try:
            resolve_key(value)
        except ValueError as exc:
            raise ValueError(f"hotkeys.{name} no es válida: {exc}") from exc

    _check("ptt", hotkeys["ptt"], allow_empty=False)
    _check("toggle", hotkeys["toggle"], allow_empty=False, allow_list=True)
    _check("load_model_key", hotkeys.get("load_model_key", ""), allow_empty=True)
    _check("cancel", hotkeys.get("cancel", ""), allow_empty=True)


def _normalize_hotkeys(hotkeys: dict) -> None:
    """Replace unsupported key combinations with the hotkey's default, in place.

    Older configs may hold a list such as ["ctrl", "alt", "d"]. The listener
    only ever matched its first element, so refusing to start would punish
    users who upgrade; falling back to the default key keeps the app usable.
    The file is not rewritten: write_config rebuilds the whole file from the
    template, so persisting one value here would reset every other setting.
    Settings saved from the UI replace the old value anyway.
    """
    value = hotkeys.get("toggle")
    if isinstance(value, list) and len(value) > 1:
        default = DEFAULTS["hotkeys"]["toggle"]
        log.warning(
            "hotkeys.toggle = %s es una combinación de teclas y no está "
            "soportada; se usa la tecla por defecto '%s'.",
            value,
            default,
        )
        hotkeys["toggle"] = default


def _atomic_write_text(path: pathlib.Path, text: str) -> None:
    """Write *text* to *path* so readers never see a partial file.

    The content goes to a temp file in the same directory (same filesystem, so
    os.replace is atomic) and only replaces the target once fully on disk. A
    crash mid-write used to leave a truncated config.toml that stopped the app
    from starting.
    """
    fd, tmp_name = tempfile.mkstemp(
        dir=path.parent, prefix=path.name + ".", suffix=".tmp"
    )
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as f:
            f.write(text)
            f.flush()
            os.fsync(f.fileno())
        os.replace(tmp_name, path)
    except BaseException:
        try:
            os.unlink(tmp_name)
        except OSError:
            pass
        raise


def _write_default_config(path: pathlib.Path) -> None:
    """Write a commented default config.toml."""
    _atomic_write_text(path, DEFAULT_TOML_CONTENT)


_TOML_ESCAPES = {
    "\\": "\\\\",
    '"': '\\"',
    "\b": "\\b",
    "\t": "\\t",
    "\n": "\\n",
    "\f": "\\f",
    "\r": "\\r",
}


def _toml_string(value: str) -> str:
    """Format *value* as a TOML basic string, escaping what the spec requires."""
    out = []
    for ch in value:
        if ch in _TOML_ESCAPES:
            out.append(_TOML_ESCAPES[ch])
        elif ord(ch) < 0x20 or ord(ch) == 0x7F:
            out.append(f"\\u{ord(ch):04x}")
        else:
            out.append(ch)
    return '"' + "".join(out) + '"'


def detect_optimal_model(config: dict) -> str:
    """Detectar modelo óptimo según VRAM disponible (GPU) o RAM total (CPU/MPS).

    Mapeo:
        < 4 GB  -> tiny
        4-6 GB  -> base
        6-10 GB -> small
        10-16 GB-> medium
        > 16 GB -> large-v3

    Without an NVIDIA GPU (CPU/MPS) the cap is "small" regardless of RAM:
    medium and large-v3 are 1.5-3 GB downloads and take tens of seconds per
    dictation on a CPU, which is worse than a smaller model.
    """
    from whisperkey.platform import get_platform
    import subprocess
    import shutil

    platform = get_platform()
    device, _ = platform.detect_gpu()

    try:
        import psutil

        total_gb = 8.0  # default safe fallback
        if device == "cuda":
            nvidia_smi = shutil.which("nvidia-smi")
            if nvidia_smi is not None:
                try:
                    from whisperkey import proc

                    res = proc.run(
                        [nvidia_smi, "--query-gpu=memory.total", "--format=csv,noheader,nounits"],
                        capture_output=True,
                        text=True,
                        timeout=5
                    )
                    if res.returncode == 0:
                        total_gb = float(res.stdout.strip()) / 1024.0
                        log.info("VRAM detectada via nvidia-smi: %.1f GB", total_gb)
                except Exception:
                    pass
        else:
            total_bytes = psutil.virtual_memory().total
            total_gb = total_bytes / (1024 ** 3)
            log.info("RAM detectada: %.1f GB (CPU)", total_gb)
    except Exception as exc:
        log.warning("No se pudo detectar memoria: %s. Usando 'tiny'.", exc)
        return "tiny"

    if total_gb < 4:
        return "tiny"
    elif total_gb < 6:
        return "base"
    elif total_gb < 10 or device != "cuda":
        return "small"
    elif total_gb < 16:
        return "medium"
    else:
        return "large-v3"


def _legacy_repo_config_path() -> pathlib.Path:
    """Ruta legacy: config.toml en la raíz del repositorio (usada solo para migración)."""
    from whisperkey.platform import get_platform
    return get_platform().get_project_root() / "config.toml"


def get_config_path() -> str:
    """Return config path: %APPDATA%/WhisperKey/config.toml when frozen, else project root."""
    import sys
    if getattr(sys, 'frozen', False):
        from whisperkey.platform import get_platform
        platform = get_platform()
        appdata_dir = platform.get_appdata_dir()
        appdata_dir.mkdir(parents=True, exist_ok=True)
        return str(appdata_dir / 'config.toml')
    else:
        from whisperkey.platform import get_platform
        return str(get_platform().get_project_root() / 'config.toml')


def migrate_config_if_needed() -> None:
    """Copy config from project root to AppData on first frozen run."""
    import sys
    import shutil

    if not getattr(sys, 'frozen', False):
        return

    appdata_config = pathlib.Path(os.environ['APPDATA']) / 'WhisperKey' / 'config.toml'
    if appdata_config.exists():
        return

    from whisperkey.platform import get_platform
    old_config = get_platform().get_project_root() / 'config.toml'

    if old_config.exists():
        appdata_config.parent.mkdir(parents=True, exist_ok=True)
        try:
            shutil.copy2(old_config, appdata_config)
            log.info("Migrated config to %s", appdata_config)
        except Exception as exc:
            log.warning("Failed to migrate config: %s", exc)


def _migrate_legacy_config() -> None:
    """Migra config.toml desde la raíz del repo hacia ~/.whisperkey/config.toml una sola vez."""
    legacy = _legacy_repo_config_path()
    canonical = pathlib.Path(get_config_path())
    if canonical.exists():
        return
    if legacy.exists():
        try:
            import shutil
            shutil.copy2(legacy, canonical)
            log.info("Configuración migrada de %s a %s", legacy, canonical)
        except Exception as exc:
            log.warning("No se pudo migrar config legacy %s: %s", legacy, exc)


def is_first_run(path: str | None = None) -> bool:
    """Retorna True si no hay config o si app.first_run es True."""
    if path is None:
        path = get_config_path()
    _migrate_legacy_config()
    p = pathlib.Path(path)
    if not p.exists():
        return True
    try:
        with open(p, "rb") as f:
            cfg = tomllib.load(f)
        return cfg.get("app", {}).get("first_run", True)
    except Exception:
        return True


def write_config(path: str | None, config_dict: dict) -> None:
    """Escribe config.toml preservando comentarios de DEFAULT_TOML_CONTENT.

    Actualiza únicamente los valores presentes en *config_dict*; el resto
    del contenido (incluyendo comentarios y estructura) se conserva tal cual.
    """
    if path is None:
        path = get_config_path()
        _migrate_legacy_config()
    p = pathlib.Path(path)
    p.parent.mkdir(parents=True, exist_ok=True)
    lines = DEFAULT_TOML_CONTENT.splitlines(keepends=True)
    current_section: str | None = None
    out_lines: list[str] = []

    for line in lines:
        stripped = line.strip()
        if stripped.startswith("[") and stripped.endswith("]"):
            current_section = stripped[1:-1].strip()
            out_lines.append(line)
            continue

        if not stripped or stripped.startswith("#") or "=" not in stripped:
            out_lines.append(line)
            continue

        key = stripped.split("=", 1)[0].strip()
        if (
            current_section
            and current_section in config_dict
            and key in config_dict[current_section]
        ):
            value = config_dict[current_section][key]
            indent = line[: len(line) - len(line.lstrip())]
            if isinstance(value, str):
                formatted = _toml_string(value)
            elif isinstance(value, bool):
                formatted = str(value).lower()
            else:
                formatted = str(value)
            out_lines.append(f"{indent}{key} = {formatted}\n")
        else:
            out_lines.append(line)

    _atomic_write_text(p, "".join(out_lines))


def _backup_timestamp() -> str:
    """Timestamp used in backup names; a function so tests can pin it."""
    return datetime.datetime.now().strftime("%Y%m%d-%H%M%S")


def _unique_backup_path(path: pathlib.Path) -> pathlib.Path:
    """Backup path next to *path* that never overwrites an earlier backup."""
    base = path.with_name(f"{path.name}.bak-{_backup_timestamp()}")
    candidate = base
    counter = 1
    while candidate.exists():
        candidate = base.with_name(f"{base.name}-{counter}")
        counter += 1
    return candidate


def _recover_from_corrupt_config(path: pathlib.Path, exc: Exception) -> dict:
    """Return defaults for a corrupt *path*, keeping the user's bytes safe.

    The bad file is moved to a unique ``config.toml.bak-<timestamp>`` before
    fresh defaults are written. If it cannot be moved, nothing is overwritten
    and the app runs on in-memory defaults; likewise if the new file cannot be
    written.
    """
    try:
        backup = _unique_backup_path(path)
        os.replace(path, backup)
    except OSError as backup_exc:
        log.warning(
            "config.toml está dañado (%s) y no se pudo respaldar (%s). Se deja "
            "el archivo intacto y se usan los valores por defecto en esta sesión.",
            exc,
            backup_exc,
        )
        return copy.deepcopy(DEFAULTS)

    log.warning(
        "config.toml está dañado (%s). Se guardó una copia en %s y se "
        "restauran los valores por defecto.",
        exc,
        backup,
    )
    try:
        _write_default_config(path)
    except OSError as write_exc:
        log.warning(
            "No se pudo escribir el config por defecto (%s). Se usan los "
            "valores por defecto en esta sesión.",
            write_exc,
        )
    return copy.deepcopy(DEFAULTS)


def load_config(path: str | None = None) -> dict:
    """Carga config.toml, fusiona con DEFAULTS y valida. Crea el archivo si no existe."""
    if path is None:
        path = get_config_path()
    _migrate_legacy_config()

    p = pathlib.Path(path)
    if not p.exists():
        log.info(
            "config.toml no encontrado, creando con valores por defecto en %s",
            p.resolve(),
        )
        _write_default_config(p)
        return copy.deepcopy(DEFAULTS)

    try:
        with open(p, "rb") as f:
            user_config = tomllib.load(f)
    except (tomllib.TOMLDecodeError, UnicodeDecodeError) as exc:
        # A corrupt file used to end the app with a silent exit on every
        # launch. The user's file is only ever replaced after it was moved to
        # a backup; if that is impossible, it is left untouched and this run
        # uses in-memory defaults.
        return _recover_from_corrupt_config(p, exc)

    config = _deep_merge(DEFAULTS, user_config)
    _normalize_hotkeys(config["hotkeys"])
    _validate(config)
    return config


def is_model_downloaded(model_name: str) -> bool:
    """Verifica si los archivos del modelo ya están descargados en ~/.whisperkey/models/."""
    if model_name == "auto":
        model_name = "tiny"
    models_dir = pathlib.Path.home() / ".whisperkey" / "models"
    model_file = models_dir / f"ggml-{model_name}.bin"
    return model_file.exists()
