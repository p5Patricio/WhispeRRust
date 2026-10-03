"""The persistent load-failure notice offers a retry and never stacks."""

from __future__ import annotations

from unittest.mock import MagicMock

import pytest

from whisperkey import failure_dialog
from whisperkey.errors import LoadFailure

FAILURE = LoadFailure(kind="network", message="sin red", overlay="o", tray="t")


@pytest.fixture
def fake_ctk(monkeypatch: pytest.MonkeyPatch):
    ctk = MagicMock()
    created: list[MagicMock] = []

    def toplevel(master=None):
        window = MagicMock()
        created.append(window)
        return window

    ctk.CTkToplevel.side_effect = toplevel
    buttons: dict[str, object] = {}

    def button(parent, text="", command=None, **kwargs):
        buttons[text] = command
        return MagicMock()

    ctk.CTkButton.side_effect = button
    monkeypatch.setattr(failure_dialog, "ctk", ctk)
    failure_dialog._open.clear()
    yield ctk, created, buttons
    failure_dialog._open.clear()


class TestShowLoadFailure:
    def test_retry_closes_the_dialog_and_reloads(self, fake_ctk) -> None:
        _, created, buttons = fake_ctk
        on_retry = MagicMock()

        failure_dialog.show_load_failure(None, FAILURE, on_retry)
        buttons["Reintentar"]()

        created[0].destroy.assert_called_once()
        on_retry.assert_called_once()
        assert failure_dialog._open == {}

    def test_close_does_not_retry(self, fake_ctk) -> None:
        _, created, buttons = fake_ctk
        on_retry = MagicMock()

        failure_dialog.show_load_failure(None, FAILURE, on_retry)
        buttons["Cerrar"]()

        created[0].destroy.assert_called_once()
        on_retry.assert_not_called()

    def test_a_second_failure_reuses_the_open_dialog(self, fake_ctk) -> None:
        _, created, _ = fake_ctk

        failure_dialog.show_load_failure(None, FAILURE, MagicMock())
        failure_dialog.show_load_failure(None, FAILURE, MagicMock())

        assert len(created) == 1

    def test_a_new_dialog_can_open_after_closing(self, fake_ctk) -> None:
        _, created, buttons = fake_ctk

        failure_dialog.show_load_failure(None, FAILURE, MagicMock())
        buttons["Cerrar"]()
        failure_dialog.show_load_failure(None, FAILURE, MagicMock())

        assert len(created) == 2

    def test_without_customtkinter_it_is_a_noop(self, monkeypatch) -> None:
        monkeypatch.setattr(failure_dialog, "ctk", None)
        failure_dialog.show_load_failure(None, FAILURE, MagicMock())
