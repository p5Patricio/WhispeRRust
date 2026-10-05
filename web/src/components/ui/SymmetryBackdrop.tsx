import './SymmetryBackdrop.css';

/**
 * CSS-only hero backdrop: a masked grid and a soft glow. No JS and no
 * continuous animation. The parent must be `position: relative`.
 */
export default function SymmetryBackdrop() {
  return (
    <div className="symmetry-backdrop" aria-hidden="true">
      <div className="symmetry-backdrop__grid" />
      <div className="symmetry-backdrop__glow" />
    </div>
  );
}
