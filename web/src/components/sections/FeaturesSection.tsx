import { AudioLines, ClipboardCheck, Cpu, Gamepad2, Languages, PictureInPicture2 } from 'lucide-react';
import InfoCard from '../ui/InfoCard';
import SectionHeading from '../ui/SectionHeading';
import './CardGrid.css';

const FEATURES = [
  {
    icon: Cpu,
    title: 'Proceso CUDA aislado',
    text: 'whisper-rs corre en un sidecar independiente (wk-inference) que habla NDJSON dentro de un Win32 Job Object: si cierras la app, el proceso termina con ella.',
  },
  {
    icon: AudioLines,
    title: 'Sin cortes al pensar',
    text: 'Transcribe todo al soltar y pega una sola vez. Las pausas para pensar no cortan la frase; dictados de más de 25 s se dividen en una pausa real y se unen. Pulsaciones muy cortas o silenciosas se descartan.',
  },
  {
    icon: Languages,
    title: 'Bilingüe y Spanglish técnico',
    text: 'Entiende español e inglés mezclados con detección automática de idioma y un prompt inicial opcional para sesgar nombres propios y términos técnicos.',
  },
  {
    icon: Gamepad2,
    title: 'Game Mode y VRAM bajo control',
    text: 'Un solo interruptor detiene el proceso del modelo y libera toda la VRAM de tu GPU. Al desactivarlo, el modelo vuelve a cargarse.',
  },
  {
    icon: PictureInPicture2,
    title: 'Píldora flotante e historial',
    text: 'Overlay sin robar foco (Listening, Recording, Transcribing con segundos, Cancelled, Error) e historial con búsqueda, grupos por día y copia en un clic.',
  },
  {
    icon: ClipboardCheck,
    title: 'Pega limpio y sin rastro',
    text: 'Inyecta el texto donde esté tu cursor mediante Ctrl+V y restaura el contenido previo de tu portapapeles.',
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
            title="Nativo en Rust, pensado para dictar todos los días."
            description="Captura de audio con cpal, inferencia CUDA aislada en wk-inference e interfaz React sobre Tauri 2."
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
