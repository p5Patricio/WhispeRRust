"""Instalador de WhisperKey.

Uso: python install.py
Requiere: Python 3.12+.
"""

from __future__ import annotations

import shutil
import subprocess
import sys
import venv
from pathlib import Path

from whisperkey.platform import get_platform

platform = get_platform()

HERE = platform.get_project_root()
VENV_DIR = HERE / ".venv"
PYTHON = platform.get_venv_python()
REQUIREMENTS = HERE / "requirements.txt"


def step(n: int, total: int, msg: str) -> None:
    print(f"\n[{n}/{total}] {msg}")


def ok(msg: str) -> None:
    print(f"  OK  {msg}")


def warn(msg: str) -> None:
    print(f"  AVISO  {msg}")


def fail(msg: str) -> None:
    print(f"\n  ERROR: {msg}")
    sys.exit(1)


# ── 1. Verificar Python ────────────────────────────────────────────────────────


def check_python() -> None:
    step(1, 4, "Verificando Python...")
    v = sys.version_info
    if v < (3, 12):
        fail(
            f"Se requiere Python 3.12 o superior. Tenés Python {v.major}.{v.minor}.\n"
            "  Descargá la versión correcta desde https://www.python.org/downloads/"
        )
    ok(f"Python {v.major}.{v.minor}.{v.micro}")


# ── 2. Crear entorno virtual ──────────────────────────────────────────────────


def create_venv() -> None:
    step(2, 4, "Creando entorno virtual...")
    if VENV_DIR.exists():
        warn(f".venv ya existe en {VENV_DIR}. Se reutilizará.")
        ok("Entorno virtual existente")
        return
    venv.create(str(VENV_DIR), with_pip=True)
    ok(f"Entorno virtual creado en {VENV_DIR}")


# ── 3. Instalar dependencias ──────────────────────────────────────────────────


def install_deps() -> None:
    step(3, 4, "Instalando dependencias...")

    def run_pip(*args: str) -> None:
        cmd = [str(PYTHON), "-m", "pip", *args]
        result = subprocess.run(cmd, capture_output=False)
        if result.returncode != 0:
            fail(f"pip falló con código {result.returncode}. Revisá el output de arriba.")

    run_pip("install", "--upgrade", "pip", "--quiet")
    ok("pip actualizado")

    print("  Instalando dependencias del proyecto...")
    run_pip("install", "-r", str(REQUIREMENTS), "--quiet")
    ok("Dependencias instaladas")


# ── 4. Generar lanzador y autostart ───────────────────────────────────────────


def generate_launcher() -> None:
    step(4, 4, "Generando lanzador...")
    platform.generate_launcher()
    ok("Lanzador generado")

    try:
        answer = input(
            "\n  ¿Quieres que WhisperKey inicie automáticamente con el equipo? [s/N] "
        ).strip().lower()
    except EOFError:  # sin terminal interactiva: no se decide por el usuario
        answer = ""
    if answer in ("s", "si", "sí", "y", "yes"):
        try:
            platform.setup_autostart()
            ok("Inicio automático configurado")
        except Exception as exc:
            warn(f"No se pudo configurar inicio automático: {exc}")
    else:
        ok("Inicio automático omitido")


# ── Resumen ───────────────────────────────────────────────────────────────────


def print_summary() -> None:
    print("\n" + "=" * 60)
    print("  WhisperKey instalado correctamente")
    print("=" * 60)
    print(f"  Proyecto:     {HERE}")
    print(f"  Entorno:      {VENV_DIR}")
    print(f"  Python:       {PYTHON}")
    print()
    print("  Para iniciar WhisperKey:")
    if sys.platform == "win32":
        print("    Doble clic en lanzador.vbs")
    else:
        print("    ./run.sh")
    print()
    print("  Para iniciar desde terminal:")
    print(f"    {PYTHON} -m whisperkey")
    print("=" * 60 + "\n")


# ── Main ──────────────────────────────────────────────────────────────────────


def main() -> None:
    if hasattr(sys.stdout, "reconfigure"):
        sys.stdout.reconfigure(encoding="utf-8", errors="replace")

    print("\nWhisperKey — Instalador")
    print("=" * 60)

    check_python()
    create_venv()
    install_deps()
    generate_launcher()
    print_summary()


if __name__ == "__main__":
    main()
