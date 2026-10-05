import { Languages, Lock, MemoryStick, MousePointerClick, PictureInPicture2, Zap } from 'lucide-react';
import InfoCard from '../ui/InfoCard';
import SectionHeading from '../ui/SectionHeading';
import './CardGrid.css';

const FEATURES = [
  {
    icon: Zap,
    title: 'Motor C++ residente',
    text: 'El modelo queda cargado en memoria. Cada dictado paga solo la inferencia, no la carga desde disco.',
  },
  {
    icon: Lock,
    title: 'Privado por construcción',
    text: 'Tu voz no sale de tu computadora. Sin metadatos, sin llamadas a servidores remotos, sin cuentas.',
  },
  {
    icon: Languages,
    title: 'Spanglish técnico',
    text: '«Haz un pull request», «revisa el backend», «deploy en staging». Entiende cómo hablas de verdad.',
  },
  {
    icon: MousePointerClick,
    title: 'Inyección transparente',
    text: 'El texto aparece en VS Code, Cursor, Slack u Obsidian. Tu portapapeles queda como estaba.',
  },
  {
    icon: PictureInPicture2,
    title: 'Indicador discreto',
    text: 'Una píldora en la esquina te dice si está escuchando o transcribiendo. Nada más ocupa la pantalla.',
  },
  {
    icon: MemoryStick,
    title: 'Control de la VRAM',
    text: 'Libera la memoria de la GPU desde la bandeja cuando necesites todo el equipo para otra cosa.',
  },
];

export default function FeaturesSection() {
  return (
    <section id="caracteristicas" className="section" aria-labelledby="features-title">
      <div className="container">
        <div className="section__head">
          <SectionHeading
            id="features-title"
            eyebrow="Cómo está hecho"
            title="Rápido porque no sale de tu máquina."
            description="Un motor en C++ que se queda cargado, y un pipeline de audio que no pierde una sílaba."
          />
        </div>
        <div className="card-grid">
          {FEATURES.map((f) => (
            <InfoCard key={f.title} icon={f.icon} title={f.title} text={f.text} />
          ))}
        </div>
      </div>
    </section>
  );
}
