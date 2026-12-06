// The mark, as a component. The same paths are the window icon, the installer
// icon and the favicon: one drawing, every size, one accent colour on a flat
// field (the design rules ban a gradient on a surface, and a mark is a surface).
export function LogoMark({ size = 24, className }: { size?: number; className?: string }) {
  return (
    <svg viewBox="0 0 512 512" width={size} height={size} className={className} role="img" aria-label="FlowGet">
      <rect x="4" y="4" width="504" height="504" rx="164" fill="var(--core-primary-500, #2B5BE4)" />
      <rect x="4" y="4" width="504" height="504" rx="164" fill="none" stroke="#FFFFFF" strokeOpacity="0.16" strokeWidth="4" />
      <g fill="#FCFCFC">
        <rect x="198" y="128" width="146" height="62" rx="31" />
        <rect x="198" y="202" width="114" height="62" rx="31" />
        <rect x="198" y="128" width="64" height="176" />
        <path d="M158 296h144q8 0 4 8l-65 98q-11 16-22 0l-65-98q-4-8 4-8Z" />
      </g>
    </svg>
  );
}

/** The studio mark: a D with a play notch, on the darkest allowed surface. */
export function StudioMark({ size = 24 }: { size?: number }) {
  return (
    <svg viewBox="0 0 512 512" width={size} height={size} role="img" aria-label="DeveloApp">
      <rect x="4" y="4" width="504" height="504" rx="164" fill="#000000" />
      <rect x="4" y="4" width="504" height="504" rx="164" fill="none" stroke="#FFFFFF" strokeOpacity="0.14" strokeWidth="4" />
      <path d="M168 140 H262 A116 116 0 0 1 262 372 H168 Z" fill="none" stroke="#22D3EE" strokeWidth="34" strokeLinejoin="round" />
      <path d="M262 196 L330 256 L262 316 Z" fill="#22D3EE" />
    </svg>
  );
}
