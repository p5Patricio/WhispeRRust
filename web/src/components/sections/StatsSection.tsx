import './StatsSection.css';

// Verifiable facts only; no invented benchmarks or usage numbers.
const FACTS = [
  { value: 'Rust + Tauri 2', note: 'Motor whisper-rs (CUDA) aislado en un proceso con Win32 Job Object' },
  { value: 'Auto por VRAM', note: 'Modelos tiny, base, small, medium, large-v1/v2/v3 y large-v3-turbo' },
  { value: 'ES / EN', note: 'Bilingüe, Spanglish técnico, idioma automático y prompt inicial' },
  { value: '100 % local', note: 'Sin nube ni cuentas; código abierto bajo licencia MIT' },
];

export default function StatsSection() {
  return (
    <section className="facts" aria-label="Datos clave de WhispeRRust">
      <div className="container">
        <dl className="facts__grid">
          {FACTS.map((f) => (
            <div className="facts__item" key={f.value}>
              <dt className="facts__value">{f.value}</dt>
              <dd className="facts__note">{f.note}</dd>
            </div>
          ))}
        </dl>
      </div>
    </section>
  );
}
