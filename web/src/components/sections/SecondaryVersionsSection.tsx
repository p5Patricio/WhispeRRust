import Button from '../ui/Button';
import CutCard from '../ui/CutCard';
import SectionHeading from '../ui/SectionHeading';
import { LEGACY_V1_URL, LEGACY_V2_URL, RELEASES_URL } from '../../constants';
import './SecondaryVersionsSection.css';

const LEGACY_OPTIONS = [
  {
    name: 'WhisperKey Python v2 (Python + binarios C++ de whisper.cpp)',
    note: 'Funciona en CPU o GPU, con instalador de ~28 MB en los releases v1.x.',
    links: [
      { label: 'Rama v2-python-whispercpp', href: LEGACY_V2_URL },
      { label: 'Instaladores v1.x en Releases', href: RELEASES_URL },
    ],
  },
  {
    name: 'WhisperKey Python v1 (faster-whisper)',
    note: 'Primera versión en Python basada en faster-whisper.',
    links: [{ label: 'Rama v1-python-fasterwhisper', href: LEGACY_V1_URL }],
  },
];

export default function SecondaryVersionsSection() {
  return (
    <section id="otras-versiones" className="section secondary" aria-labelledby="secondary-title">
      <div className="container">
        <div className="section__head secondary__head">
          <SectionHeading
            id="secondary-title"
            eyebrow="Opciones secundarias"
            title="¿Sin GPU NVIDIA o buscas las versiones anteriores?"
            description="WhispeRRust (Rust) es el producto principal del repositorio. Si tu equipo no tiene GPU NVIDIA con CUDA o prefieres las versiones anteriores, siguen disponibles en sus propias ramas:"
          />
        </div>

        <div className="secondary__list">
          {LEGACY_OPTIONS.map((opt) => (
            <CutCard flat className="secondary__item" key={opt.name}>
              <div className="secondary__info">
                <h3 className="secondary__name">{opt.name}</h3>
                <p className="secondary__note">{opt.note}</p>
              </div>
              <div className="secondary__links">
                {opt.links.map((link) => (
                  <Button key={link.label} variant="link" href={link.href} external arrow>
                    {link.label}
                  </Button>
                ))}
              </div>
            </CutCard>
          ))}
        </div>

        <p className="secondary__migration">
          ¿Vienes de la versión de Python? WhispeRRust importa tu <code>%APPDATA%\WhisperKey\config.toml</code> una
          sola vez y reutiliza los modelos ya descargados en <code>~/.whisperkey/models</code>.
        </p>
      </div>
    </section>
  );
}
