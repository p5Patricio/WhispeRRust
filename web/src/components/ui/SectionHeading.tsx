import type { ReactNode } from 'react';
import './SectionHeading.css';

interface SectionHeadingProps {
  /** Small mono label above the title. */
  eyebrow?: ReactNode;
  title: ReactNode;
  /** Supporting copy under the title, capped at ~60ch. */
  description?: ReactNode;
  as?: 'h2' | 'h3';
  align?: 'left' | 'center';
  size?: 'xl' | 'lg';
  className?: string;
  /** Lets a parent <section> point at the title with aria-labelledby. */
  id?: string;
}

/**
 * Eyebrow + title + description. Syne is reserved for this level
 * (and the hero H1); never use it below H2/H3.
 */
export default function SectionHeading({
  eyebrow,
  title,
  description,
  as: Tag = 'h2',
  align = 'left',
  size = 'lg',
  className = '',
  id,
}: SectionHeadingProps) {
  return (
    <div className={`sh-wrap sh-wrap--${align} ${className}`.trim()}>
      {eyebrow && <span className="sh-eyebrow">{eyebrow}</span>}
      <Tag id={id} className={`sh-title sh-title--${size}`}>
        {title}
      </Tag>
      {description && <p className="sh-description">{description}</p>}
    </div>
  );
}
