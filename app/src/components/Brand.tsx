// The mark, as components: the SVG lives in one place (`mark.ts`) and the same
// paths are the window icon, the installer icon and the favicon - one drawing,
// every size.
export const MARK_BODY =
  "M256 4C185 4 4 185 4 256S185 508 256 508 508 327 508 256 327 4 256 4Z";

export function LogoMark({ size = 24, className }: { size?: number; className?: string }) {
  return (
    <svg viewBox="0 0 512 512" width={size} height={size} className={className} aria-label="FlowGet">
      <defs>
        <linearGradient id="fg-mark" x1="0" y1="0" x2="512" y2="512" gradientUnits="userSpaceOnUse">
          <stop offset="0" stopColor="#7C5CFF" />
          <stop offset="0.45" stopColor="#4F7CFF" />
          <stop offset="1" stopColor="#22D3EE" />
        </linearGradient>
      </defs>
      <rect x="4" y="4" width="504" height="504" rx="164" fill="url(#fg-mark)" />
      <rect x="4" y="4" width="504" height="504" rx="164" fill="none" stroke="#fff" strokeOpacity="0.2" strokeWidth="5" />
      <g fill="#fff">
        <rect x="198" y="128" width="146" height="62" rx="31" />
        <rect x="198" y="202" width="114" height="62" rx="31" />
        <rect x="198" y="128" width="64" height="176" />
        <path d="M158 296h144q8 0 4 8l-65 98q-11 16-22 0l-65-98q-4-8 4-8Z" />
      </g>
    </svg>
  );
}
