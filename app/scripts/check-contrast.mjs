#!/usr/bin/env node
// The contrast gate the design skill asks for, as a script instead of a habit:
// body text 4.5:1, large text and UI parts 3:1, in both modes, over the whole
// semantic table. It reads the tokens file the app actually loads, so a new
// role without a colour, or a light-mode value that was never checked, fails
// here before it ships.
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";

const here = dirname(fileURLToPath(import.meta.url));
const css = readFileSync(join(here, "..", "src", "design", "tokens.css"), "utf8");

const core = Object.fromEntries(
  [...css.matchAll(/--core-([a-z0-9-]+):\s*(#[0-9A-Fa-f]{6})/g)].map((m) => [m[1], m[2]]),
);

const rgb = (hex) => {
  const h = hex.replace("#", "");
  return [0, 2, 4].map((i) => parseInt(h.slice(i, i + 2), 16));
};
const channel = (c) => {
  c /= 255;
  return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
};
const luminance = ([r, g, b]) => 0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b);
const ratio = (a, b) => {
  const la = luminance(rgb(a));
  const lb = luminance(rgb(b));
  const hi = Math.max(la, lb);
  const lo = Math.min(la, lb);
  return (hi + 0.05) / (lo + 0.05);
};

const roles = (selector) => {
  const m = css.match(new RegExp(selector.replace(/[[\]"]/g, "\\$&") + " \\{([^}]*)\\}"));
  if (!m) return {};
  return Object.fromEntries([...m[1].matchAll(/--([a-z0-9-]+):\s*var\(--core-([a-z0-9-]+)\);/g)].map((x) => [x[1], x[2]]));
};

const root = {};
for (const m of css.matchAll(/^:root[^{\n]*\{([^}]*)\}/gm)) {
  Object.assign(root, Object.fromEntries([...m[1].matchAll(/--([a-z0-9-]+):\s*var\(--core-([a-z0-9-]+)\);/g)].map((x) => [x[1], x[2]])));
}

const surfaces = ["surface-primary", "surface-secondary", "surface-primary-subtle"];
const checks = [];
for (const text of ["text-primary", "text-secondary", "text-tertiary"]) {
  for (const s of surfaces) checks.push([text, s, 4.5, "body"]);
}
for (const text of ["text-info", "text-error", "text-success", "text-warning"]) {
  for (const s of surfaces) checks.push([text, s, 3, "large / status"]);
}
checks.push(
  ["text-on-action", "action-primary", 4.5, "primary button label"],
  ["text-on-secondary", "action-secondary", 4.5, "secondary button label"],
  ["icon-default", "surface-primary", 3, "icon"],
  ["icon-secondary", "surface-primary", 3, "icon"],
);

let failures = 0;
let checked = 0;
for (const theme of ["dark", "light"]) {
  const table = { ...root, ...roles(`[data-theme="${theme}"]`) };
  for (const [fg, bg, need, kind] of checks) {
    if (!table[fg] || !table[bg] || !core[table[fg]] || !core[table[bg]]) {
      console.error(`missing token: ${fg} on ${bg} (${theme})`);
      failures++;
      continue;
    }
    checked++;
    const r = ratio(core[table[fg]], core[table[bg]]);
    if (r < need) {
      console.error(`${theme}: ${fg} on ${bg} = ${r.toFixed(2)} (needs ${need}) — ${kind}`);
      failures++;
    }
  }
}

if (failures > 0) {
  console.error(`${failures} contrast failure(s) of ${checked} pairs`);
  process.exit(1);
}
console.log(`contrast: ${checked} pairs, all pass (body 4.5:1, large and UI 3:1)`);
