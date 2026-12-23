/** The Coris mark (`assets/brand/coris-mark.svg`), in the colors of the theme. */
export function Mark({ size = 24 }: { size?: number }) {
  return (
    <svg className="mark" width={size} height={size} viewBox="0 0 64 64" aria-hidden>
      <g
        transform="translate(1.25 0)"
        fill="none"
        strokeLinecap="round"
        strokeLinejoin="round"
        strokeWidth="5"
      >
        <path d="M12 32C25 32 32 42 47.85 46.85" stroke="var(--mark-branch)" />
        <path d="M47.85 17.15A21 21 0 1 0 47.85 46.85" stroke="currentColor" />
        <g fill="var(--mark-ground)" strokeWidth="3.6">
          <circle cx="47.85" cy="17.15" r="4.6" stroke="currentColor" />
          <circle cx="12" cy="32" r="4.6" stroke="currentColor" />
          <circle cx="47.85" cy="46.85" r="4.6" stroke="currentColor" />
          <circle cx="30.5" cy="37.6" r="4.6" stroke="var(--mark-branch)" />
        </g>
      </g>
    </svg>
  );
}

export function Lockup() {
  return (
    <span className="lockup">
      <Mark />
      Coris
    </span>
  );
}
