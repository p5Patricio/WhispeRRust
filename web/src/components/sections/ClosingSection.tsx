import { Download } from 'lucide-react';
import Button from '../ui/Button';
import SectionHeading from '../ui/SectionHeading';
import './ClosingSection.css';

interface ClosingSectionProps {
  version: string;
  downloadUrl: string;
}

export default function ClosingSection({ version, downloadUrl }: ClosingSectionProps) {
  return (
    <section className="section closing" aria-labelledby="closing-title">
      <div className="container">
        <SectionHeading
          id="closing-title"
          size="xl"
          title="Escribe a la velocidad a la que hablas."
          description="Gratis, sin registro, y tu voz no se va a ningún lado."
        />
        <div className="closing__actions">
          <Button variant="primary" size="lg" href={downloadUrl} leadingIcon={<Download size={18} />}>
            Descargar WhispeRRust
          </Button>
          <p className="mono-label closing__meta">{version} · Windows 10/11 64-bit · NVIDIA CUDA · ~470 MB</p>
        </div>
      </div>
    </section>
  );
}
