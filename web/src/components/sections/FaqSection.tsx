import { useState } from 'react';
import { Plus } from 'lucide-react';
import SectionHeading from '../ui/SectionHeading';
import './FaqSection.css';

const QUESTIONS = [
  {
    q: '¿Necesito una placa de video potente?',
    a: 'No. WhisperKey trae un motor optimizado para CPU con instrucciones AVX y AVX2. Si tienes una NVIDIA GTX o RTX, descarga sola el runtime CUDA y acelera la transcripción.',
  },
  {
    q: '¿Qué modelos de Whisper puedo usar?',
    a: 'Los cinco oficiales en formato GGML: tiny, base, small, medium y large-v3. Se cambian desde Configuración, sin reinstalar nada. Para Spanglish, small o superior.',
  },
  {
    q: '¿Puedo cambiar las teclas?',
    a: 'Sí. Push-to-Talk, Toggle y la de cancelar se reasignan desde Configuración, capturando en vivo la combinación que prefieras.',
  },
  {
    q: '¿Cómo se actualiza?',
    a: 'Sola. Cuando hay una versión nueva te avisa, verifica el instalador contra su hash y actualiza con un clic. Tus ajustes y modelos quedan donde están.',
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
