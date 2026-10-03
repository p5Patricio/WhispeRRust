"""Reglas del sistema de diseño que se rompieron una vez y no deben repetirse."""

from __future__ import annotations

import pytest

from whisperkey import theme


class TestBordesOptIn:
    """Un borde por defecto en CTkFrame llenaba las ventanas de líneas sueltas.

    Casi todos los frames existen sólo para maquetar y son transparentes; con
    border_width por defecto cada uno dibujaba su propia esquina redondeada, y
    quedaban fragmentos de línea que empezaban y terminaban en cualquier lado.
    """

    def test_los_frames_no_dibujan_borde_por_defecto(self) -> None:
        assert theme.build_theme()["CTkFrame"]["border_width"] == 0

    def test_las_tarjetas_piden_su_borde_explicitamente(self) -> None:
        """Si el default vuelve a 1, este test no alcanza: hay que revisar el uso."""
        import pathlib

        fuente = pathlib.Path(theme.__file__).with_name("settings_gui.py").read_text(
            encoding="utf-8"
        )
        # Las tres superficies con borde propio lo declaran en el sitio de uso.
        assert fuente.count("border_width=1, border_color=theme.BORDER") >= 3


class TestPaleta:
    def test_es_azul_sobre_negro(self) -> None:
        assert theme.BG_BASE.lower() == "#070b14"
        assert theme.ACCENT.lower() == "#2563eb"

    def test_el_tema_declara_todos_los_widgets_usados(self) -> None:
        construido = theme.build_theme()
        for widget in (
            "CTk", "CTkToplevel", "CTkFrame", "CTkButton", "CTkLabel", "CTkEntry",
            "CTkSwitch", "CTkProgressBar", "CTkSlider", "CTkComboBox",
            "CTkScrollbar", "CTkSegmentedButton", "CTkScrollableFrame", "CTkFont",
        ):
            assert widget in construido, f"falta {widget} en el tema"

    def test_el_boton_del_desplegable_se_funde_con_el_campo(self) -> None:
        """Como bloque de otro color quedaba pegado al costado, con canto duro."""
        combo = theme.build_theme()["CTkComboBox"]
        assert combo["button_color"] == combo["fg_color"]

    @pytest.mark.parametrize("nombre", ["BG_BASE", "BG_SURFACE", "BG_ELEVATED", "ACCENT", "TEXT"])
    def test_los_colores_son_hex_validos(self, nombre: str) -> None:
        valor = getattr(theme, nombre)
        assert valor.startswith("#") and len(valor) == 7
        int(valor[1:], 16)


class TestAplicacion:
    def test_apply_es_idempotente(self) -> None:
        pytest.importorskip("customtkinter")
        assert theme.apply() is True
        assert theme.apply() is True

    def test_apply_no_es_fatal_sin_customtkinter(self, monkeypatch: pytest.MonkeyPatch) -> None:
        """El diseño no puede impedir que alguien dicte."""
        monkeypatch.setattr(theme, "_applied", False)
        import builtins

        real_import = builtins.__import__

        def sin_ctk(nombre, *args, **kwargs):
            if nombre == "customtkinter":
                raise ImportError("no disponible")
            return real_import(nombre, *args, **kwargs)

        monkeypatch.setattr(builtins, "__import__", sin_ctk)
        assert theme.apply() is False


def _luminance(hex_color: str) -> float:
    """Relative luminance per WCAG 2.x."""
    channels = [int(hex_color[i : i + 2], 16) / 255 for i in (1, 3, 5)]
    lin = [c / 12.92 if c <= 0.03928 else ((c + 0.055) / 1.055) ** 2.4 for c in channels]
    return 0.2126 * lin[0] + 0.7152 * lin[1] + 0.0722 * lin[2]


def contrast(fg: str, bg: str) -> float:
    lighter, darker = sorted((_luminance(fg), _luminance(bg)), reverse=True)
    return (lighter + 0.05) / (darker + 0.05)


class TestContraste:
    """WCAG 1.4.3 (texto >= 4.5:1) y 1.4.11 (componentes de interfaz >= 3:1)."""

    @pytest.mark.parametrize("fondo", ["BG_BASE", "BG_SURFACE", "BG_ELEVATED", "BG_HOVER"])
    def test_texto_tenue_se_lee_sobre_cada_fondo(self, fondo: str) -> None:
        assert contrast(theme.TEXT_FAINT, getattr(theme, fondo)) >= 4.5

    @pytest.mark.parametrize("borde", ["BORDER", "BORDER_STRONG"])
    def test_bordes_se_distinguen_del_fondo_base(self, borde: str) -> None:
        assert contrast(getattr(theme, borde), theme.BG_BASE) >= 3.0

    def test_el_borde_fuerte_pesa_mas_que_el_borde(self) -> None:
        assert contrast(theme.BORDER_STRONG, theme.BG_BASE) >= contrast(
            theme.BORDER, theme.BG_BASE
        )

    def test_la_pista_del_switch_apagado_se_distingue_del_fondo(self) -> None:
        pista = theme.build_theme()["CTkSwitch"]["fg_color"][0]
        assert contrast(pista, theme.BG_BASE) >= 3.0
        assert contrast(pista, theme.BG_SURFACE) >= 3.0

    def test_el_texto_tenue_sigue_por_debajo_del_atenuado(self) -> None:
        assert contrast(theme.TEXT_FAINT, theme.BG_BASE) < contrast(
            theme.TEXT_MUTED, theme.BG_BASE
        )
