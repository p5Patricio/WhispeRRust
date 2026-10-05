import type { CSSProperties } from 'react';
import './Waveform.css';

/*
 * Bars grow from a horizontal axis, so the shape mirrors above/below it, and
 * the envelope is mirrored left/right too: the same idea as the studio mark.
 * Heights and timings are fixed so renders are deterministic.
 */
const HALF = 16;
const VARIATION = [1, 0.78, 0.92, 0.64, 0.86, 0.58, 0.74, 0.5, 0.66, 0.44, 0.58, 0.4, 0.5, 0.34, 0.42, 0.3, 0.24];

const BARS = Array.from({ length: HALF * 2 + 1 }, (_, i) => {
  const d = Math.abs(i - HALF);
  const envelope = Math.exp(-Math.pow(d / 9.5, 2));
  return {
    h: Math.max(0.1, +(envelope * VARIATION[d]).toFixed(3)),
    t: +(0.62 + (d % 5) * 0.09).toFixed(2),
    delay: +(-d * 0.11).toFixed(2),
  };
});

interface WaveformProps {
  /** `still` is a fixed pose; `live` rests flat and moves only while `active`. */
  mode?: 'still' | 'live';
  active?: boolean;
  size?: 'md' | 'lg';
  className?: string;
}

export default function Waveform({ mode = 'still', active = false, size = 'md', className = '' }: WaveformProps) {
  const classes = ['wave', `wave--${mode}`, `wave--${size}`, active ? 'is-active' : '', className]
    .filter(Boolean)
    .join(' ');

  return (
    <div className={classes} aria-hidden="true">
      {BARS.map((b, i) => (
        <span
          key={i}
          className="wave__bar"
          style={{ '--h': b.h, '--t': `${b.t}s`, '--d': `${b.delay}s` } as CSSProperties}
        />
      ))}
    </div>
  );
}
