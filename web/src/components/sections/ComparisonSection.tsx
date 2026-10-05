import { Check } from 'lucide-react';
import CutCard from '../ui/CutCard';
import SectionHeading from '../ui/SectionHeading';
import './ComparisonSection.css';

const ROWS = [
  ['Privacidad del audio', 'Todo en tu máquina', 'Enviado a servidores externos'],
  ['Costo', 'Gratis y de código abierto', 'Suele requerir una suscripción'],
  ['Sin conexión', 'Funciona completo', 'Requiere internet siempre'],
  ['Spanglish técnico', 'Nativo, con contexto propio', 'Rígido o de un solo idioma'],
  ['Auditoría', 'Código abierto, licencia MIT', 'Propietario y cerrado'],
];

export default function ComparisonSection() {
  return (
    <section id="comparativa" className="section" aria-labelledby="comparison-title">
      <div className="container">
        <div className="section__head">
          <SectionHeading id="comparison-title" eyebrow="Sin letra chica" title="Local contra la nube." />
        </div>

        <CutCard flat className="compare">
          <table className="compare__table">
            <thead>
              <tr>
                <th scope="col">Característica</th>
                <th scope="col" className="compare__us">
                  WhisperKey
                </th>
                <th scope="col">Servicios en la nube</th>
              </tr>
            </thead>
            <tbody>
              {ROWS.map(([topic, ours, theirs]) => (
                <tr key={topic}>
                  <th scope="row">{topic}</th>
                  <td className="compare__us">
                    <div className="compare__yes">
                      <Check size={15} strokeWidth={2.25} aria-hidden="true" />
                      <span>{ours}</span>
                    </div>
                  </td>
                  <td className="compare__them">{theirs}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </CutCard>
      </div>
    </section>
  );
}
