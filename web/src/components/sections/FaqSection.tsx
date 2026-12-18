import { useState } from 'react';
import { Plus } from 'lucide-react';
import SectionHeading from '../ui/SectionHeading';
import './FaqSection.css';

const QUESTIONS = [
  {
    q: '¿Necesito una GPU NVIDIA para usar WhispeRRust?',
    a: 'Sí. Esta versión requiere una GPU NVIDIA con CUDA; el soporte solo CPU está planificado y todavía no está disponible. Si tu equipo no tiene GPU NVIDIA, revisa las opciones secundarias más abajo.',
  },
  {
    q: '¿Por qué el instalador pesa alrededor de 470 MB?',
    a: 'Porque el instalador NSIS empaqueta las librerías del runtime CUDA necesarias para ejecutar whisper-rs en tu GPU sin instalar dependencias aparte. Los modelos se descargan bajo demanda desde Hugging Face.',
  },
  {
    q: '¿Qué modelos puedo usar y dónde se guardan?',
    a: 'En modo automático elige según tu VRAM entre tiny, base, small, medium y large-v3. También tienes large-v3-turbo y large-v1/v2 desde la sección Model de la barra lateral. Todos se guardan en ~/.whisperkey/models.',
  },
  {
    q: '¿Las pausas para pensar cortan el dictado?',
    a: 'No. Todo el dictado se transcribe al soltar la tecla y se pega una sola vez. Si superas los 25 segundos, divide en una pausa real y une el resultado. Las pulsaciones muy cortas o silenciosas se descartan sin ejecutar el modelo.',
  },
  {
    q: '¿Cómo libero la VRAM cuando voy a jugar o usar otra app pesada?',
    a: 'Activa Game Mode con un interruptor en la barra lateral: detiene el proceso del modelo y libera toda la VRAM. Al desactivarlo, el modelo vuelve a cargarse.',
  },
  {
    q: '¿Se conservan mis ajustes y modelos si ya usaba una versión anterior?',
    a: 'Sí. Al iniciar por primera vez, WhispeRRust importa una sola vez %APPDATA%\\WhisperKey\\config.toml y reutiliza los modelos ya descargados en ~/.whisperkey/models.',
  },
];

export default function FaqSection() {
  const [open, setOpen] = useState<number | null>(0);

  return (
    <section id="preguntas" className="section" aria-labelledby="faq-title">
      <div className="container">
        <div className="section__head">
          <SectionHeading id="faq-title" eyebrow="Preguntas" title="Antes de descargar." />
        </div>

        <div className="faq">
          {QUESTIONS.map((item, i) => {
            const isOpen = open === i;
            return (
              <div className={`faq__item${isOpen ? ' faq__item--open' : ''}`} key={item.q}>
                <h3 className="faq__heading">
                  <button
                    type="button"
                    id={`faq-button-${i}`}
                    className="faq__button"
                    aria-expanded={isOpen}
                    aria-controls={`faq-panel-${i}`}
                    onClick={() => setOpen(isOpen ? null : i)}
                  >
                    <span>{item.q}</span>
                    <Plus className="faq__icon" size={18} aria-hidden="true" />
                  </button>
                </h3>
                <div
                  id={`faq-panel-${i}`}
                  className="faq__panel"
                  role="region"
                  aria-labelledby={`faq-button-${i}`}
                >
                  <div className="faq__panel-inner">
                    <p>{item.a}</p>
                  </div>
                </div>
              </div>
            );
          })}
        </div>
      </div>
    </section>
  );
}
