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
    text: 'El instalador incluye small. También puedes elegir tiny, base, medium, large-v3-turbo y large-v1/v2/v3, que se descargan desde Hugging Face cuando los seleccionas.',
  },
  {
    icon: Layers,
    title: 'Arquitectura en Rust',
    text: 'Tauri 2 e interfaz React/TypeScript, audio con cpal y sidecar wk-inference con whisper-rs (CUDA o CPU) por NDJSON dentro de un Win32 Job Object.',
  },
  {
    icon: Settings,
    title: 'Bandeja, inicio y sonidos',
    text: 'Ícono en la bandeja del sistema con estado, inicio automático con Windows opcional y sonidos de notificación opcionales desde Overlay y System.',
  },
  {
    icon: Cpu,
    title: 'Requisitos',
    text: 'Windows 10 u 11 de 64 bits y un procesador con AVX2. La GPU es opcional: una NVIDIA (GTX 900 o posterior) acelera el dictado. Con gráficos AMD o Intel se usa el procesador.',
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
