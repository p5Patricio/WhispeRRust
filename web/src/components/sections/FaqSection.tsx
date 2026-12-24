import { useState } from 'react';
import { Plus } from 'lucide-react';
import SectionHeading from '../ui/SectionHeading';
import './FaqSection.css';

const QUESTIONS = [
  {
    q: '¿Necesito una GPU NVIDIA para usar WhispeRRust?',
    a: 'No. Alcanza con un procesador con AVX2. Una GPU NVIDIA es opcional: en nuestro equipo de prueba, un dictado corto tarda entre 0,2 y 0,4 s con una RTX 4060 y unos 2 s solo con el procesador.',
  },
  {
    q: '¿En qué equipos está probado?',
    a: 'En uno: Windows 11, Intel Core i7-12650H y NVIDIA RTX 4060 Laptop, con la GPU y también solo con el procesador. Debería funcionar, aunque no lo probamos, en Windows 10, en otras NVIDIA desde la GTX 900 y en equipos con gráficos AMD o Intel, que usan el procesador. No funciona en procesadores sin AVX2.',
  },
  {
    q: '¿Por qué el instalador pesa alrededor de 1 GB?',
    a: 'Porque trae todo lo necesario: el modelo small de Whisper y las librerías de CUDA. Después de instalarlo no hace falta descargar nada más para empezar a dictar.',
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
