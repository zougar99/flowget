// The scripts next to the app are read the way PowerShell reads them.
//
// This is not a style rule. `\"` inside a double-quoted string is not an
// escape in PowerShell: the quote closes the string and the rest is parsed as
// code. That shipped once (install.ps1, v0.7.0) and no job saw it: the
// extension job only read the `.js`. The reader lives in
// `tools/check-powershell.mjs` and is run here on the tree, and on a string
// built to be wrong, so the checker itself is checked.

import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";

const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, "..", "..");
const checker = join(root, "tools", "check-powershell.mjs");

function run(dir) {
  try {
    execFileSync(process.execPath, [checker], { cwd: dir, encoding: "utf8" });
    return { code: 0, out: "" };
  } catch (error) {
    return { code: error.status ?? 1, out: String(error.stderr || "") };
  }
}

test("every .ps1 in the tree reads the way PowerShell reads it", () => {
  const result = run(root);
  assert.equal(result.code, 0, result.out);
});

test("a backslash-escaped quote inside a string is caught", async () => {
  const { mkdtempSync, writeFileSync } = await import("node:fs");
  const { tmpdir } = await import("node:os");
  const dir = mkdtempSync(join(tmpdir(), "ps1-"));
  // The exact shape that shipped: a quote in a double-quoted string written
  // as `\"`, which is not an escape there.
  const bad = 'Write-Host "   says \\"connected\\" now" -ForegroundColor Gray\n';
  writeFileSync(join(dir, "bad.ps1"), bad);
  const result = run(dir);
  assert.equal(result.code, 1, "the checker passed a file PowerShell cannot read");
  assert.match(result.out, /backslash before a quote/);
});

test("a backtick-escaped quote is accepted", async () => {
  const { mkdtempSync, writeFileSync } = await import("node:fs");
  const { tmpdir } = await import("node:os");
  const dir = mkdtempSync(join(tmpdir(), "ps1-"));
  const good = 'Write-Host "   says `"connected`" now" -ForegroundColor Gray\n';
  writeFileSync(join(dir, "good.ps1"), good);
  const result = run(dir);
  assert.equal(result.code, 0, result.out);
});
