import { Download, FileDown } from 'lucide-react';
import Button from '../ui/Button';
import CutCard from '../ui/CutCard';
import SectionHeading from '../ui/SectionHeading';
import appHistory from '../../assets/app-history.png';
import appSettings from '../../assets/app-settings.png';
import './StepsSection.css';

interface StepsSectionProps {
  version: string;
  downloadUrl: string;
}

const STEPS = [
  {
    label: 'Paso 1',
    title: 'Descarga y ejecuta el instalador',
    text: 'Instalador NSIS de ~470 MB (incluye las librerías del runtime CUDA). Requiere Windows 10 u 11 de 64 bits y una GPU NVIDIA. Sin cuentas ni registro.',
    image: null,
    alt: '',
  },
  {
    label: 'Paso 2',
    title: 'Primer arranque: modelo automático para tu GPU',
    text: 'Al abrirse elige el modelo según tu VRAM y lo descarga bajo demanda desde Hugging Face en ~/.whisperkey/models. Desde la barra lateral ajustas Model, Audio, Hotkeys, Overlay y System.',
    image: appSettings,
    alt: 'Pantalla de ajustes de modelo en WhispeRRust con selección de modelo Whisper, dispositivo CUDA, idioma y prompt inicial',
  },
  {
    label: 'Paso 3',
    title: 'Mantén F9 y habla (con historial siempre a mano)',
    text: 'Mantén F9 para push-to-talk, pulsa F10 para manos libres o Esc para cancelar. Todos tus dictados quedan en Historial, agrupados por día, con búsqueda y copia en un clic.',
    image: appHistory,
    alt: 'Pantalla de historial de WhispeRRust con búsqueda de dictados, grupos por día y botón de copiar en un clic',
  },
];

export default function StepsSection({ version, downloadUrl }: StepsSectionProps) {
  return (
    <section id="empezar" className="section" aria-labelledby="steps-title">
      <div className="container">
        <div className="section__head">
          <SectionHeading id="steps-title" eyebrow="Instalación" title="Instalar, elegir modelo y hablar." />
        </div>

        <ol className="steps">
          {STEPS.map((s, i) => (
            <li className="step" key={s.title}>
              <div className="step__text">
                <p className="mono-label step__label">{s.label}</p>
                <h3 className="step__title">{s.title}</h3>
                <p className="step__copy">{s.text}</p>
                {i === 0 && (
                  <div className="step__cta">
                    <Button variant="primary" size="md" href={downloadUrl} leadingIcon={<Download size={16} />}>
                      Descargar para Windows
                    </Button>
                  </div>
                )}
              </div>

              {s.image ? (
                <CutCard flat className="step__media">
                  <img src={s.image} alt={s.alt} loading="lazy" />
                </CutCard>
              ) : (
                <CutCard flat className="step__file">
                  <FileDown size={32} strokeWidth={1.5} aria-hidden="true" />
                  <div>
                    <strong>WhispeRRust · Setup NSIS (.exe)</strong>
                    <span>~470 MB · {version} · Windows 10/11 64-bit · NVIDIA CUDA</span>
                  </div>
                </CutCard>
              )}
            </li>
          ))}
        </ol>
      </div>
    </section>
  );
}
