import { Download } from 'lucide-react';
import Button from '../ui/Button';
import CutCard from '../ui/CutCard';
import GithubMark from '../ui/GithubMark';
import SymmetryBackdrop from '../ui/SymmetryBackdrop';
import Waveform from '../ui/Waveform';
import { REPO_URL } from '../../constants';
import pillListening from '../../assets/pill-escuchando.png';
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
        <p className="mono-label hero__eyebrow">{version} · Local · Sin nube</p>

        <h1 className="hero__title">Dictado por voz que no sale de tu equipo.</h1>

        <Waveform mode="still" size="lg" className="hero__wave" />

        <p className="hero__lead">
          Convierte tu voz en texto donde ya estás escribiendo. Whisper corre en tu propia GPU o CPU, entiende el
          Spanglish técnico y pega el resultado en cualquier aplicación.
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
          <li>Instalador de 28 MB</li>
          <li>Windows 10 y 11 · 64 bits</li>
          <li>Licencia MIT</li>
        </ul>

        <CutCard flat className="hero__product">
          <img
            className="hero__pill"
            src={pillListening}
            width={351}
            height={86}
            alt="Indicador de WhisperKey mostrando «Escuchando»"
          />
          <div className="hero__product-meta">
            <p>Esto es todo lo que aparece en pantalla mientras dictas.</p>
            <p className="hero__hint">
              Mantén <kbd className="keycap">F9</kbd> y habla
            </p>
          </div>
        </CutCard>
      </div>
    </section>
  );
}
