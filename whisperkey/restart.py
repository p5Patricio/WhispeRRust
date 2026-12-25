"""Relaunch WhisperKey after a settings change.

The single-instance mutex is the catch: a replacement started while the current
process still holds it would see "already running" and exit at once. So the
replacement is launched first with ``WHISPERKEY_RESTARTING`` set, and waits for
the mutex while the current instance shuts down cleanly (its normal quit path
releases the mutex as its last step).
"""

from __future__ import annotations

import logging
import os
import pathlib
import subprocess
import sys
import time
from typing import Callable, MutableMapping

from whisperkey import proc

log = logging.getLogger(__name__)

RESTART_ENV = "WHISPERKEY_RESTARTING"
# Longest the replacement waits for the old instance to release the mutex.
LOCK_WAIT_SECONDS = 30.0
_LOCK_POLL_SECONDS = 0.25


def relaunch_command(frozen: bool, executable: str) -> list[str]:
    """Command line that starts WhisperKey the way this process was started."""
    if frozen:
        return [executable]
    return [executable, "-m", "whisperkey"]


def spawn_replacement() -> None:
    """Start a new WhisperKey process that waits for this one to exit.

    Raises OSError when the process cannot be started; the caller must then
    keep the current instance running.
    """
    frozen = bool(getattr(sys, "frozen", False))
    command = relaunch_command(frozen, sys.executable)
    env = dict(os.environ)
    env[RESTART_ENV] = "1"

    kwargs: dict = {
        "env": env,
        "stdin": subprocess.DEVNULL,
        "stdout": subprocess.DEVNULL,
        "stderr": subprocess.DEVNULL,
        "close_fds": True,
    }
    if not frozen:
        # `python -m whisperkey` needs the project root to import the package.
        kwargs["cwd"] = str(pathlib.Path(__file__).resolve().parent.parent)
    if sys.platform == "win32":
        # proc.popen adds CREATE_NO_WINDOW; the new group keeps the child
        # independent of this process's Ctrl+C handling.
        kwargs["creationflags"] = subprocess.CREATE_NEW_PROCESS_GROUP
    else:
        kwargs["start_new_session"] = True

    log.info("Reiniciando WhisperKey: %s", command)
    proc.popen(command, **kwargs)


def acquire_lock_for_start(
    platform,
    environ: MutableMapping[str, str] | None = None,
    timeout: float = LOCK_WAIT_SECONDS,
    sleep: Callable[[float], None] = time.sleep,
    monotonic: Callable[[], float] = time.monotonic,
) -> tuple[bool, object | None]:
    """Take the single-instance lock, waiting for it when this is a restart.

    A normal launch keeps the old behaviour: a second instance gives up at once.
    A launch started by :func:`spawn_replacement` retries until the previous
    instance has released the lock or *timeout* seconds have passed.
    """
    env = os.environ if environ is None else environ
    restarting = env.pop(RESTART_ENV, None) is not None

    is_single, lock = platform.acquire_single_instance_lock()
    if is_single or not restarting:
        return is_single, lock

    deadline = monotonic() + timeout
    while not is_single and monotonic() < deadline:
        sleep(_LOCK_POLL_SECONDS)
        is_single, lock = platform.acquire_single_instance_lock()
    return is_single, lock
