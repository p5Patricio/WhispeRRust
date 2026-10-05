import type { AriaAttributes, HTMLAttributes, ReactNode } from 'react';
import './Button.css';

export interface ButtonProps
  extends Omit<HTMLAttributes<HTMLElement>, 'children' | 'className' | 'style' | 'aria-current'> {
  /** Visual role. Only one `primary` per view/section. */
  variant?: 'primary' | 'secondary' | 'link' | 'icon';
  size?: 'sm' | 'md' | 'lg';
  /** Renders an `<a>`. Combine with `external` for target/rel. */
  href?: string;
  external?: boolean;
  /** Trailing arrow that nudges 3px right on hover. */
  arrow?: boolean;
  leadingIcon?: ReactNode;
  /** Square, text-less button. Implied by `variant="icon"`; pair with `aria-label`. */
  iconOnly?: boolean;
  className?: string;
  children?: ReactNode;
  type?: 'button' | 'submit' | 'reset';
  disabled?: boolean;
  'aria-current'?: AriaAttributes['aria-current'];
}

const ArrowIcon = () => (
  <svg className="sc-btn__arrow" viewBox="0 0 16 16" fill="none" aria-hidden="true">
    <path
      d="M2.5 8h10M8.5 3.5 13 8l-4.5 4.5"
      stroke="currentColor"
      strokeWidth="1.6"
      strokeLinecap="round"
      strokeLinejoin="round"
    />
  </svg>
);

/**
 * The one button component — "symmetric cut". Renders `<a>` when `href`
 * is set, otherwise `<button>`.
 */
export default function Button({
  variant = 'primary',
  size = 'md',
  href,
  external = false,
  arrow = false,
  leadingIcon,
  iconOnly = false,
  className = '',
  children,
  type = 'button',
  disabled,
  ...rest
}: ButtonProps) {
  const isLink = variant === 'link';
  const isIconVariant = variant === 'icon';
  const squareOnly = iconOnly || isIconVariant;

  const classes = [
    isLink ? 'sc-link' : 'sc-btn',
    isLink ? '' : `sc-btn--${isIconVariant ? 'secondary' : variant}`,
    isLink ? '' : `sc-btn--${size}`,
    squareOnly && !isLink ? 'sc-btn--icon-only' : '',
    isIconVariant ? 'sc-btn--icon' : '',
    className,
  ]
    .filter(Boolean)
    .join(' ');

  const content = (
    <>
      {leadingIcon && (
        <span className="sc-btn__icon" aria-hidden="true">
          {leadingIcon}
        </span>
      )}
      {children}
      {arrow && <ArrowIcon />}
    </>
  );

  if (href) {
    return (
      <a
        href={href}
        target={external ? '_blank' : undefined}
        rel={external ? 'noopener noreferrer' : undefined}
        className={classes}
        {...rest}
      >
        {content}
      </a>
    );
  }

  return (
    <button type={type} className={classes} disabled={disabled} {...rest}>
      {content}
    </button>
  );
}
