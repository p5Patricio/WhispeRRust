import type { LucideIcon } from 'lucide-react';
import CutCard from './CutCard';
import './InfoCard.css';

interface InfoCardProps {
  icon: LucideIcon;
  title: string;
  text: string;
}

/** Icon + title + copy tile used by the features and documentation grids. */
export default function InfoCard({ icon: Icon, title, text }: InfoCardProps) {
  return (
    <CutCard as="article" className="info-card">
      <span className="info-card__icon" aria-hidden="true">
        <Icon size={20} strokeWidth={1.75} />
      </span>
      <h3 className="info-card__title">{title}</h3>
      <p className="info-card__text">{text}</p>
    </CutCard>
  );
}
