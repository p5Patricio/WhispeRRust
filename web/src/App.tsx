import { useEffect, useState } from 'react';
import Footer from './components/layout/Footer';
import Navbar from './components/layout/Navbar';
import BuiltBySection from './components/sections/BuiltBySection';
import ClosingSection from './components/sections/ClosingSection';
import ComparisonSection from './components/sections/ComparisonSection';
import DemoSection from './components/sections/DemoSection';
import DocsSection from './components/sections/DocsSection';
import FaqSection from './components/sections/FaqSection';
import FeaturesSection from './components/sections/FeaturesSection';
import HeroSection from './components/sections/HeroSection';
import SecondaryVersionsSection from './components/sections/SecondaryVersionsSection';
import StatsSection from './components/sections/StatsSection';
import StepsSection from './components/sections/StepsSection';
import { FALLBACK_DOWNLOAD, FALLBACK_VERSION, REPO } from './constants';

export default function App() {
  const [version, setVersion] = useState(FALLBACK_VERSION);
  const [downloadUrl, setDownloadUrl] = useState(FALLBACK_DOWNLOAD);

  useEffect(() => {
    const controller = new AbortController();
    fetch(`https://api.github.com/repos/${REPO}/releases/latest`, { signal: controller.signal })
      .then((r) => r.json())
      .then((release) => {
        // v1.x releases are the Python app: never offer them as WhispeRRust.
        const major = Number(/^v?(\d+)\./.exec(release.tag_name ?? '')?.[1]);
        if (!(major >= 2)) return;
        setVersion(release.tag_name);
        const exe = release.assets?.find((a: { name?: string }) => a.name?.endsWith('.exe'));
        if (exe?.browser_download_url) setDownloadUrl(exe.browser_download_url);
      })
      .catch(() => {
        // Offline or rate-limited: the fallback version and URL stay.
      });
    return () => controller.abort();
  }, []);

  return (
    <>
      <a href="#contenido" className="skip-link">
        Saltar al contenido
      </a>
      <Navbar downloadUrl={downloadUrl} />
      <main id="contenido">
        <HeroSection version={version} downloadUrl={downloadUrl} />
        <DemoSection />
        <StatsSection />
        <FeaturesSection />
        <ComparisonSection />
        <StepsSection version={version} downloadUrl={downloadUrl} />
        <DocsSection />
        <FaqSection />
        <SecondaryVersionsSection />
        <BuiltBySection />
        <ClosingSection version={version} downloadUrl={downloadUrl} />
      </main>
      <Footer />
    </>
  );
}
