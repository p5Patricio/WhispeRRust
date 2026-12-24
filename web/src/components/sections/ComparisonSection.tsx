import { Check } from 'lucide-react';
import CutCard from '../ui/CutCard';
import SectionHeading from '../ui/SectionHeading';
import './ComparisonSection.css';

const ROWS = [
  ['Privacidad del audio', '100 % local, nada sale de tu equipo', 'Audio enviado a servidores externos'],
  ['Funcionamiento sin conexión', 'Totalmente offline tras descargar el modelo', 'Requiere internet siempre'],
  ['Costo y código', 'Gratis y abierto bajo licencia MIT', 'Suele requerir suscripción y código cerrado'],
  ['Spanglish técnico', 'Bilingüe ES/EN con detección automática y prompt inicial', 'Suele fallar al alternar idiomas'],
  ['Gestión de recursos', 'Game Mode libera toda la VRAM con un interruptor', 'Sujeto a límites y cuotas del servicio'],
  ['Requisito actual', 'Windows 10/11 64-bit con GPU NVIDIA (CUDA)', 'Cualquier equipo con conexión'],
];

export default function ComparisonSection() {
  return (
    <section id="comparativa" className="section" aria-labelledby="comparison-title">
      <div className="container">
        <div className="section__head">
          <SectionHeading id="comparison-title" eyebrow="Sin letra chica" title="Local contra la nube." />
        </div>

        <CutCard flat className="compare">
          {/* Explicit roles keep the table semantics when phones switch it to grid. */}
          <table role="table" className="compare__table">
            <thead role="rowgroup">
              <tr role="row">
                <th role="columnheader" scope="col">Característica</th>
                <th role="columnheader" scope="col" className="compare__us">
                  WhispeRRust
                </th>
                <th role="columnheader" scope="col">Dictado en la nube</th>
              </tr>
            </thead>
            <tbody role="rowgroup">
              {ROWS.map(([topic, ours, theirs]) => (
                <tr role="row" key={topic}>
                  <th role="rowheader" scope="row">{topic}</th>
                  <td role="cell" className="compare__us">
                    <div className="compare__yes">
                      <Check size={15} strokeWidth={2.25} aria-hidden="true" />
                      <span>{ours}</span>
                    </div>
                  </td>
                  <td role="cell" className="compare__them">{theirs}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </CutCard>
      </div>
    </section>
  );
}
