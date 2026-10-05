import { BookOpen, Brain, Keyboard, Layers, Settings, Wrench } from 'lucide-react';
import Button from '../ui/Button';
import InfoCard from '../ui/InfoCard';
import SectionHeading from '../ui/SectionHeading';
import { REPO_URL } from '../../constants';
import './CardGrid.css';
import './DocsSection.css';

const DOCS = [
  {
    icon: Settings,
    title: 'Dónde vive tu configuración',
    text: 'En %APPDATA%\\WhisperKey\\config.toml. Se crea solo, comentado, la primera vez que abres la aplicación.',
  },
  {
    icon: Keyboard,
    title: 'Cambiar las teclas',
    text: 'Bandeja del sistema → Configuración → Hotkeys. Captura la combinación en vivo y guarda.',
  },
  {
    icon: Brain,
    title: 'Elegir el modelo',
    text: 'Cinco modelos GGML según tu equipo. «Automático» elige por ti mirando la memoria disponible.',
  },
  {
    icon: Layers,
    title: 'Cómo funciona por dentro',
    text: 'Un whisper-server residente con un endpoint HTTP local. El audio se procesa ahí mismo y nunca sale a internet.',
  },
  {
    icon: Wrench,
    title: 'Si algo no anda',
    text: '¿No graba? Espera a que el ícono esté en verde. ¿No pega el texto? Prueba en el Bloc de notas: algunas apps como administrador bloquean la simulación de teclado.',
  },
  {
    icon: BookOpen,
    title: '¿Más detalle?',
    text: 'El README en GitHub tiene la arquitectura completa, el troubleshooting extendido y cómo compilar desde el código.',
  },
];

export default function DocsSection() {
  return (
    <section id="documentacion" className="section" aria-labelledby="docs-title">
      <div className="container">
        <div className="section__head">
          <SectionHeading id="docs-title" eyebrow="Documentación" title="Todo lo que hace falta saber." />
        </div>
        <div className="card-grid">
          {DOCS.map((d) => (
            <InfoCard key={d.title} icon={d.icon} title={d.title} text={d.text} />
          ))}
        </div>
        <div className="docs__more">
          <Button variant="link" href={`${REPO_URL}#readme`} external arrow>
            Leer el README completo
          </Button>
        </div>
      </div>
    </section>
  );
}
