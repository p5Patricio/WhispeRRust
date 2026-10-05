import { SC_MARK } from '../../constants';
import './Wordmark.css';

interface WordmarkProps {
  /** Mark height in px (never below 24). */
  size?: number;
}

/** Symmetrical Code mark + wordmark; the mark is always an <img>, never recolored. */
export default function Wordmark({ size = 36 }: WordmarkProps) {
  return (
    <span className="wordmark">
      <img src={SC_MARK} alt="" width={size} height={size} />
      <span className="wordmark__text" style={{ fontSize: Math.round(size * 0.55) }}>
        Symmetrical<span className="wordmark__code">Code</span>
      </span>
    </span>
  );
}
