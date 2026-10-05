import { createElement, forwardRef } from 'react';
import type { CSSProperties, ElementType, HTMLAttributes, ReactNode } from 'react';
import './CutCard.css';

export interface CutCardProps extends Omit<HTMLAttributes<HTMLElement>, 'color'> {
  /** Element to render — 'div' (default) or 'article'. */
  as?: ElementType;
  /** Hover/focus ring and corner detail color. Defaults to `--brand-blue`. */
  accentColor?: string;
  /** Skips the hover lift for panels that are not clickable tiles. */
  flat?: boolean;
  children?: ReactNode;
}

/**
 * Cut-corner card: top-left and bottom-right cut at 45°, no rounded corners,
 * 1px ring that follows the diagonals (see CutCard.css).
 */
const CutCard = forwardRef<HTMLElement, CutCardProps>(function CutCard(
  { as = 'div', accentColor, flat = false, className = '', style, children, ...rest },
  ref,
) {
  const mergedStyle: CSSProperties = {
    ...(accentColor ? ({ '--cc-accent': accentColor } as CSSProperties) : {}),
    ...style,
  };

  return createElement(
    as,
    {
      ref,
      className: `cc-card${flat ? ' cc-card--flat' : ''} ${className}`.trim(),
      style: mergedStyle,
      ...rest,
    },
    children,
    <span key="cc-corner-tl" className="cc-card__corner cc-card__corner--tl" aria-hidden="true" />,
    <span key="cc-corner-br" className="cc-card__corner cc-card__corner--br" aria-hidden="true" />,
  );
});

export default CutCard;
