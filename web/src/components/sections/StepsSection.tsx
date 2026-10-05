import { Download, FileDown } from 'lucide-react';
import Button from '../ui/Button';
import CutCard from '../ui/CutCard';
import SectionHeading from '../ui/SectionHeading';
import appHome from '../../assets/app-inicio.png';
import appSettings from '../../assets/app-ajustes.png';
import './StepsSection.css';

interface StepsSectionProps {
  version: string;
  downloadUrl: string;
}

const STEPS = [
  {
    label: 'Paso 1',
    title: 'Descarga el instalador',
    text: 'Un archivo de 28 MB. Sin cuentas, sin tarjetas, sin telemetría. Se instala sin permisos de administrador.',
    image: null,
    alt: '',
  },
  {
    label: 'Paso 2',
    title: 'El asistente hace el resto',
    text: 'Detecta si tienes GPU NVIDIA o solo CPU, prueba el micrófono y te deja capturar tus propias teclas.',
    image: appHome,
    alt: 'Asistente de bienvenida de WhisperKey mostrando la detección de hardware',
  },
  {
    label: 'Paso 3',
    title: 'Ajusta lo que quieras, cuando quieras',
    text: 'Modelo, micrófono, teclas, indicador e historial. Todo desde la bandeja del sistema, sin tocar un archivo de configuración.',
    image: appSettings,
    alt: 'Ventana de ajustes de WhisperKey',
  },
];

export default function StepsSection({ version, downloadUrl }: StepsSectionProps) {
  return (
    <section id="empezar" className="section" aria-labelledby="steps-title">
      <div className="container">
        <div className="section__head">
          <SectionHeading id="steps-title" eyebrow="Instalación" title="Instalar y hablar." />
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
                      Descargar ahora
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
                    <strong>WhisperKey-Setup.exe</strong>
                    <span>28 MB · {version} · Windows 10 y 11</span>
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
