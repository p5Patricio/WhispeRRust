import type { PointerEvent } from 'react';
import { Mic } from 'lucide-react';
import Button from '../ui/Button';
import CutCard from '../ui/CutCard';
import SectionHeading from '../ui/SectionHeading';
import Waveform from '../ui/Waveform';
import { useDictationDemo } from '../../useDictationDemo';
import pillListening from '../../assets/pill-escuchando.png';
import pillTranscribing from '../../assets/pill-transcribiendo.png';
import './DemoSection.css';

const SAMPLES = [
  'Haz un git push al branch de staging, despliega en Kubernetes y corre los tests de integración.',
  'Revisa el pull request de autenticación, agrega los logs en el backend y verifica el endpoint de Whisper.',
  'Crea una migración en PostgreSQL para los usuarios activos y optimiza las queries con un índice.',
] as const;

const STATUS_LABEL = {
  listening: 'Escuchando',
  transcribing: 'Transcribiendo',
  ready: 'Listo',
} as const;

export default function DemoSection() {
  const { status, text, start, stop } = useDictationDemo(SAMPLES);
  const listening = status === 'listening';
  const transcribing = status === 'transcribing';

  const onPointerDown = (e: PointerEvent<HTMLElement>) => {
    if (e.pointerType === 'mouse' && e.button !== 0) return;
    // Capture keeps the release event coming even if the pointer drifts off the button.
    e.currentTarget.setPointerCapture?.(e.pointerId);
    start();
  };

  return (
    <section id="dictado" className="section" aria-labelledby="demo-title">
      <div className="container">
        <div className="section__head">
          <SectionHeading
            id="demo-title"
            eyebrow="Pruébalo aquí"
            title="Mantén la tecla. Habla. Suelta."
            description="Así se siente dictar con WhisperKey. Mantén presionado el botón, o la tecla F9 de tu teclado, y suelta cuando termines."
          />
        </div>

        <CutCard flat className={`demo${listening ? ' demo--listening' : ''}`}>
          <div className="demo__bar">
            <p className="demo__status" data-status={status}>
              <span className="demo__dot" aria-hidden="true" />
              {STATUS_LABEL[status]}
            </p>
            <span className="demo__meta">whisper.cpp · local</span>
          </div>

          <div className="demo__stage">
            <Waveform mode="live" active={listening} />
            <div className="demo__pill-slot">
              {listening || transcribing ? (
                <img
                  className="demo__pill"
                  src={listening ? pillListening : pillTranscribing}
                  alt={`Indicador de WhisperKey: ${STATUS_LABEL[status]}`}
                />
              ) : (
                <span className="demo__idle">Esperando tu voz</span>
              )}
            </div>
          </div>

          <div className="demo__output" aria-live="polite" aria-busy={transcribing}>
            {text}
            {(listening || transcribing) && <span className="demo__caret" aria-hidden="true" />}
          </div>

          <div className="demo__controls">
            <Button
              variant="primary"
              size="lg"
              className="demo__hold"
              leadingIcon={<Mic size={18} />}
              aria-pressed={listening}
              onPointerDown={onPointerDown}
              onPointerUp={stop}
              onPointerCancel={stop}
              onKeyDown={(e) => {
                if (e.key === ' ' || e.key === 'Enter') start();
              }}
              onKeyUp={(e) => {
                if (e.key === ' ' || e.key === 'Enter') stop();
              }}
              onBlur={stop}
              onContextMenu={(e) => e.preventDefault()}
            >
              {listening ? 'Suelta para transcribir' : 'Mantén para dictar'}
            </Button>
            <span className="demo__or">
              o mantén <kbd className="keycap">F9</kbd>
            </span>
          </div>
        </CutCard>
      </div>
    </section>
  );
}
