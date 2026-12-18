import { useEffect, useRef, useState } from 'react';
import { Download, Menu, Moon, Sun, X } from 'lucide-react';
import Button from '../ui/Button';
import GithubMark from '../ui/GithubMark';
import { REPO_URL, SC_MARK, SC_URL, WHISPERRUST_MARK } from '../../constants';
import { useTheme } from '../../theme';
import './Navbar.css';

const LINKS = [
  { href: '#dictado', label: 'Dictado' },
  { href: '#caracteristicas', label: 'Características' },
  { href: '#empezar', label: 'Instalar' },
  { href: '#documentacion', label: 'Documentación' },
  { href: '#preguntas', label: 'Preguntas' },
];

const TOGGLE_ID = 'nav-menu-toggle';

export default function Navbar({ downloadUrl }: { downloadUrl: string }) {
  const { theme, toggleTheme } = useTheme();
  const [scrolled, setScrolled] = useState(false);
  const [menuOpen, setMenuOpen] = useState(false);
  const sheetRef = useRef<HTMLDivElement>(null);
  const wasOpenRef = useRef(false);

  useEffect(() => {
    const onScroll = () => setScrolled(window.scrollY > 8);
    onScroll();
    window.addEventListener('scroll', onScroll, { passive: true });
    return () => window.removeEventListener('scroll', onScroll);
  }, []);

  // Scroll lock, Escape to close, and the page behind the sheet made inert.
  useEffect(() => {
    if (!menuOpen) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setMenuOpen(false);
    };
    const onResize = () => {
      if (window.innerWidth >= 1200) setMenuOpen(false);
    };
    const behind = document.querySelectorAll<HTMLElement>('main, footer');
    document.body.style.overflow = 'hidden';
    behind.forEach((el) => el.setAttribute('inert', ''));
    window.addEventListener('keydown', onKey);
    window.addEventListener('resize', onResize);
    return () => {
      document.body.style.overflow = '';
      behind.forEach((el) => el.removeAttribute('inert'));
      window.removeEventListener('keydown', onKey);
      window.removeEventListener('resize', onResize);
    };
  }, [menuOpen]);

  // Focus moves into the sheet on open and returns to the trigger on close.
  useEffect(() => {
    if (menuOpen) {
      wasOpenRef.current = true;
      sheetRef.current?.querySelector<HTMLElement>('a, button')?.focus();
    } else if (wasOpenRef.current) {
      wasOpenRef.current = false;
      document.getElementById(TOGGLE_ID)?.focus();
    }
  }, [menuOpen]);

  const closeMenu = () => setMenuOpen(false);
  const themeLabel = theme === 'dark' ? 'Cambiar a tema claro' : 'Cambiar a tema oscuro';

  return (
    <>
      <header className={`nav${scrolled ? ' nav--scrolled' : ''}`}>
        <div className="container nav__inner">
          <div className="nav__brand">
            <a href="#inicio" className="nav__home" onClick={closeMenu}>
              <img src={WHISPERRUST_MARK} alt="" width={32} height={32} />
              <span className="nav__name">WhispeRRust</span>
            </a>
            <span className="nav__divider" aria-hidden="true" />
            <a
              href={SC_URL}
              className="nav__studio"
              target="_blank"
              rel="noopener noreferrer"
              aria-label="Hecho por Symmetrical Code (se abre en una pestaña nueva)"
            >
              <img src={SC_MARK} alt="" width={24} height={24} />
              <span className="nav__studio-text">by Symmetrical Code</span>
            </a>
          </div>

          <nav className="nav__links" aria-label="Secciones">
            {LINKS.map((l) => (
              <a key={l.href} href={l.href}>
                {l.label}
              </a>
            ))}
          </nav>

          <div className="nav__actions">
            <Button variant="icon" size="sm" onClick={toggleTheme} aria-label={themeLabel} title={themeLabel}>
              {theme === 'dark' ? <Sun size={15} aria-hidden="true" /> : <Moon size={15} aria-hidden="true" />}
            </Button>

            <span className="nav__only-desktop">
              <Button
                variant="icon"
                size="sm"
                href={REPO_URL}
                external
                aria-label="Repositorio en GitHub"
                title="Repositorio en GitHub"
              >
                <GithubMark size={15} />
              </Button>
            </span>

            <span className="nav__only-desktop">
              <Button variant="primary" size="sm" href={downloadUrl}>
                Descargar
              </Button>
            </span>

            {/* Wrapped in a span: the button's display rule would otherwise beat a hide class on it. */}
            <span className="nav__only-mobile">
              <Button
                variant="icon"
                size="sm"
                id={TOGGLE_ID}
                onClick={() => setMenuOpen((open) => !open)}
                aria-label={menuOpen ? 'Cerrar menú' : 'Abrir menú'}
                aria-expanded={menuOpen}
                aria-controls="nav-sheet"
              >
                {menuOpen ? <X size={16} aria-hidden="true" /> : <Menu size={16} aria-hidden="true" />}
              </Button>
            </span>
          </div>
        </div>
      </header>

      {menuOpen && (
        <div ref={sheetRef} id="nav-sheet" className="nav-sheet" role="dialog" aria-modal="true" aria-label="Menú">
          <nav className="nav-sheet__links" aria-label="Secciones">
            {LINKS.map((l) => (
              <a key={l.href} href={l.href} onClick={closeMenu}>
                {l.label}
              </a>
            ))}
          </nav>
          <div className="nav-sheet__actions">
            <Button
              variant="primary"
              size="md"
              href={downloadUrl}
              leadingIcon={<Download size={16} />}
              onClick={closeMenu}
            >
              Descargar
            </Button>
            <Button variant="secondary" size="md" href={REPO_URL} external leadingIcon={<GithubMark size={16} />}>
              Código en GitHub
            </Button>
          </div>
        </div>
      )}
    </>
  );
}
