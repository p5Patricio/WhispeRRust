import Button from '../ui/Button';
import CutCard from '../ui/CutCard';
import SectionHeading from '../ui/SectionHeading';
import Wordmark from '../ui/Wordmark';
import { SC_TAGLINE, SC_URL } from '../../constants';
import './BuiltBySection.css';

export default function BuiltBySection() {
  return (
    <section id="hecho-por" className="section" aria-labelledby="built-by-title">
      <div className="container built-by">
        <SectionHeading
          id="built-by-title"
          eyebrow="Hecho por"
          title="WhispeRRust lo construye Symmetrical Code."
          description="Symmetrical Code es un estudio de desarrollo de software. Diseñamos y construimos productos digitales, y WhispeRRust es uno de ellos: una herramienta nativa de dictado local, de código abierto y pensada para quienes escriben todos los días."
        />

        <CutCard flat className="built-by__card">
          <Wordmark size={48} />
          <p className="built-by__tagline">{SC_TAGLINE}</p>
          <Button variant="secondary" size="md" href={SC_URL} external arrow>
            Conoce Symmetrical Code
          </Button>
        </CutCard>
      </div>
    </section>
  );
}
