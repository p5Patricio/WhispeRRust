import Wordmark from '../ui/Wordmark';
import {
  LEGACY_V1_URL,
  LEGACY_V2_URL,
  RELEASES_URL,
  REPO_URL,
  SC_TAGLINE,
  SC_URL,
} from '../../constants';
import './Footer.css';

const PROJECT_LINKS = [
  { label: 'Repositorio', href: REPO_URL },
  { label: 'Releases', href: RELEASES_URL },
  { label: 'Novedades', href: `${REPO_URL}/blob/main/CHANGELOG.md` },
  { label: 'Documentación', href: `${REPO_URL}#readme` },
  { label: 'Reportar un problema', href: `${REPO_URL}/issues` },
  { label: 'Licencia MIT', href: `${REPO_URL}/blob/main/LICENSE` },
];

const LEGACY_LINKS = [
  { label: 'Python v2 (whisper.cpp)', href: LEGACY_V2_URL },
  { label: 'Python v1 (faster-whisper)', href: LEGACY_V1_URL },
  { label: 'Instaladores v1.x', href: RELEASES_URL },
];

export default function Footer() {
  return (
    <footer className="footer">
      <div className="container footer__inner">
        <div className="footer__grid">
          <div className="footer__studio">
            <a href={SC_URL} target="_blank" rel="noopener noreferrer" aria-label="Symmetrical Code (se abre en una pestaña nueva)">
              <Wordmark size={36} />
            </a>
            <p className="footer__tagline">{SC_TAGLINE}</p>
          </div>

          <nav aria-labelledby="footer-project">
            <p id="footer-project" className="mono-label footer__label">
              WhispeRRust
            </p>
            <ul className="footer__links">
              {PROJECT_LINKS.map((l) => (
                <li key={l.href}>
                  <a href={l.href} target="_blank" rel="noopener noreferrer">
                    {l.label}
                  </a>
                </li>
              ))}
            </ul>
          </nav>

          <nav aria-labelledby="footer-legacy">
            <p id="footer-legacy" className="mono-label footer__label">
              Versiones anteriores
            </p>
            <ul className="footer__links">
              {LEGACY_LINKS.map((l) => (
                <li key={l.label}>
                  <a href={l.href} target="_blank" rel="noopener noreferrer">
                    {l.label}
                  </a>
                </li>
              ))}
            </ul>
          </nav>

          <nav aria-labelledby="footer-studio">
            <p id="footer-studio" className="mono-label footer__label">
              Symmetrical Code
            </p>
            <ul className="footer__links">
              <li>
                <a href={SC_URL} target="_blank" rel="noopener noreferrer">
                  Sitio del estudio
                </a>
              </li>
            </ul>
          </nav>
        </div>

        <p className="footer__legal">
          © 2026 Symmetrical Code · WhispeRRust es software libre bajo licencia MIT
        </p>
      </div>
    </footer>
  );
}
