// The speed series, as a line and a quiet fill. The line is one colour (no
// gradient, no glow): the shape is the information.
export function Sparkline({ data, width = 160, height = 28 }: { data: number[]; width?: number; height?: number }) {
  if (data.length < 2) return <span style={{ width, height }} aria-hidden="true" />;
  const max = Math.max(...data, 1);
  const step = width / (data.length - 1);
  const points = data.map((v, i) => [i * step, height - 1 - (v / max) * (height - 3)] as const);

  // A straight polyline: honest to the samples, and cheap at 40 points.
  const line = points.map(([x, y], i) => `${i === 0 ? "M" : "L"} ${x.toFixed(1)} ${y.toFixed(1)}`).join(" ");
  const area = `${line} L ${width} ${height} L 0 ${height} Z`;

  return (
    <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} preserveAspectRatio="none" aria-hidden="true">
      <path d={area} fill="var(--surface-tertiary)" />
      <path d={line} fill="none" stroke="var(--icon-info)" strokeWidth="1.5" strokeLinejoin="round" strokeLinecap="round" />
    </svg>
  );
}
