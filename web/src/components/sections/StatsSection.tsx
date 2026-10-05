import './StatsSection.css';

// Verifiable facts only (see README / repo); no performance or usage numbers.
const FACTS = [
  { value: 'whisper.cpp', note: 'Corre en tu equipo, sin servidor' },
  { value: '5 modelos', note: 'De tiny a large-v3, en formato GGML' },
  { value: 'ES / EN', note: 'Spanglish técnico incluido' },
  { value: 'MIT', note: 'Código abierto y auditable' },
];

export default function StatsSection() {
  return (
    <section className="facts" aria-label="Datos de WhisperKey">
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
