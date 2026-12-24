import { Download } from 'lucide-react';
import Button from '../ui/Button';
import CutCard from '../ui/CutCard';
import GithubMark from '../ui/GithubMark';
import SymmetryBackdrop from '../ui/SymmetryBackdrop';
import Waveform from '../ui/Waveform';
import { REPO_URL } from '../../constants';
import appDictate from '../../assets/app-dictate.png';
import './HeroSection.css';

interface HeroSectionProps {
  version: string;
  downloadUrl: string;
}

export default function HeroSection({ version, downloadUrl }: HeroSectionProps) {
  return (
    <section id="inicio" className="hero">
      <SymmetryBackdrop />

      <div className="container hero__inner">
        <p className="mono-label hero__eyebrow">WhispeRRust · {version} · Rust + Tauri 2 · Local</p>

        <h1 className="hero__title">Dictado por voz nativo en Rust, sin salir de tu equipo.</h1>

        <Waveform mode="still" size="lg" className="hero__wave" />

        <p className="hero__lead">
          Aplicación nativa de escritorio para Windows hecha en Rust con Tauri 2 y whisper-rs. Habla en
          español, inglés o Spanglish técnico y el texto se pega donde está tu cursor, 100 % offline.
        </p>

        <div className="hero__actions">
          <Button variant="primary" size="lg" href={downloadUrl} leadingIcon={<Download size={18} />}>
            Descargar para Windows
          </Button>
          <Button variant="secondary" size="lg" href={REPO_URL} external leadingIcon={<GithubMark size={18} />}>
            Ver el código
          </Button>
        </div>

        <ul className="hero__facts mono-label">
          <li>Windows 10 y 11 · 64 bits</li>
          <li>GPU NVIDIA o solo CPU</li>
          <li>Modelo de voz incluido</li>
          <li>Licencia MIT</li>
        </ul>

        <p className="hero__note">
          No necesitas GPU: alcanza con el procesador. Con una NVIDIA es más rápido.{' '}
          <a href="#preguntas">Ver equipos probados</a>{' · '}
          <a href="#otras-versiones">Ver versiones anteriores</a>
        </p>

        <CutCard flat className="hero__product">
          <img
            className="hero__screen"
            src={appDictate}
            width={1920}
            height={1280}
            alt="Pantalla principal de WhispeRRust mostrando la tecla F9 de dictado, el uso de VRAM, Game Mode y el último dictado"
          />
          <div className="hero__product-bar">
            <span className="hero__status">
              <span className="hero__dot" aria-hidden="true" />
              Listo para dictar
            </span>
            <p className="hero__hint">
              <span>
                Mantén <kbd className="keycap">F9</kbd> para dictar
              </span>
              <span aria-hidden="true">·</span>
              <span>
                <kbd className="keycap">F10</kbd> manos libres
              </span>
              <span aria-hidden="true">·</span>
              <span>
                <kbd className="keycap">Esc</kbd> cancela
              </span>
            </p>
          </div>
        </CutCard>
      </div>
    </section>
  );
}
