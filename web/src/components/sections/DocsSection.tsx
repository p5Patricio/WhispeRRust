import { Brain, Cpu, Keyboard, Layers, Settings, Terminal } from 'lucide-react';
import Button from '../ui/Button';
import CutCard from '../ui/CutCard';
import InfoCard from '../ui/InfoCard';
import SectionHeading from '../ui/SectionHeading';
import { REPO_URL } from '../../constants';
import './CardGrid.css';
import './DocsSection.css';

const DOCS = [
  {
    icon: Keyboard,
    title: 'Atajos configurables',
    text: 'Por defecto: mantén F9 (push-to-talk), F10 (iniciar o detener manos libres) y Esc (cancelar el dictado en curso). Configurables desde Hotkeys en la barra lateral.',
  },
  {
    icon: Brain,
    title: 'Modelos en ~/.whisperkey/models',
    text: 'Auto elige por VRAM entre tiny, base, small, medium y large-v3; también incluye large-v3-turbo y large-v1/v2, descargados desde Hugging Face bajo demanda.',
  },
  {
    icon: Layers,
    title: 'Arquitectura en Rust',
    text: 'Tauri 2 e interfaz React/TypeScript, audio con cpal y sidecar wk-inference con whisper-rs (CUDA) por NDJSON dentro de un Win32 Job Object.',
  },
  {
    icon: Settings,
    title: 'Bandeja, inicio y sonidos',
    text: 'Ícono en la bandeja del sistema con estado, inicio automático con Windows opcional y sonidos de notificación opcionales desde Overlay y System.',
  },
  {
    icon: Cpu,
    title: 'Requisitos y estado de CPU',
    text: 'Windows 10 y 11 de 64 bits con GPU NVIDIA y CUDA. El soporte para equipos sin GPU NVIDIA (solo CPU) está planificado, todavía no disponible.',
  },
  {
    icon: Terminal,
    title: 'Compilar desde el código',
    text: 'Requiere Rust estable (MSVC), CUDA 12.x, Node y pnpm. Compila el instalador ejecutando cd desktop, pnpm install y pnpm tauri build.',
  },
];

export default function DocsSection() {
  return (
    <section id="documentacion" className="section" aria-labelledby="docs-title">
      <div className="container">
        <div className="section__head">
          <SectionHeading id="docs-title" eyebrow="Documentación" title="Detalles técnicos y compilación." />
        </div>
        <div className="card-grid">
          {DOCS.map((d) => (
            <InfoCard key={d.title} icon={d.icon} title={d.title} text={d.text} />
          ))}
        </div>

        <CutCard flat className="docs__build">
          <div className="docs__build-copy">
            <p className="mono-label docs__build-label">Compilar desde el código fuente</p>
            <p className="docs__build-req">
              Requisitos: Rust estable (MSVC), CUDA 12.x, Node y pnpm. Consulta los detalles completos en el README del
              repositorio.
            </p>
          </div>
          <pre className="docs__cmd">
            <code>
              cd desktop{'\n'}pnpm install{'\n'}pnpm tauri build
            </code>
          </pre>
        </CutCard>

        <div className="docs__more">
          <Button variant="link" href={`${REPO_URL}#readme`} external arrow>
            Leer el README completo
          </Button>
        </div>
      </div>
    </section>
  );
}
