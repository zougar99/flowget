#!/usr/bin/env node
// A reader of PowerShell string syntax, enough to catch the one mistake that
// has already reached a release: a `\"` used as an escape inside a
// double-quoted string.
//
// PowerShell does not have `\"`. A double quote inside a double-quoted string
// is `` `" `` (backtick). A backslash is a literal character the parser never
// looks at, so `"says \"hi\" ok"` closes the string at the second quote and
// parses the rest as code: from a syntax error to a command that runs with
// the wrong arguments. `pwsh` is not installed in every runner this project
// uses, and this shape of the mistake does not need a real parser to see.
//
// It also refuses a string left open at the end of the file, which is the
// other half of the same failure.

import { readFileSync, readdirSync } from "node:fs";

const problems = [];

function scan(path) {
  const src = readFileSync(path, "utf8").replace(/^\uFEFF/, "");
  const lines = src.split("\n");
  let state = null; // null | "dq" | "sq"
  let openedAt = 0;
  for (let i = 0; i < src.length; i++) {
    const c = src[i];
    if (state === null) {
      if (c === "<" && src.startsWith("<#", i)) {
        const end = src.indexOf("#>", i + 2);
        i = end < 0 ? src.length : end + 1;
        continue;
      }
      if (c === "#") {
        const end = src.indexOf("\n", i);
        i = end < 0 ? src.length : end;
        continue;
      }
      if (c === '"') state = "dq";
      else if (c === "'") state = "sq";
      if (state !== null) openedAt = i;
      continue;
    }
    if (state === "dq") {
      if (c === "`") {
        i++; // the character after a backtick is always literal
        continue;
      }
      if (c === "\\" && src[i + 1] === '"') {
        const line = src.slice(0, i).split("\n").length;
        problems.push(
          `${path}:${line}: a backslash before a quote inside a double-quoted string\n` +
            `    PowerShell writes a quote in a string as \`" , never as \\" .\n` +
            `    ${JSON.stringify(lines[line - 1].trim())}`
        );
        i += 2; // past the backslash and the quote: one problem, said once
        continue;
      }
      if (c === '"') state = null;
      continue;
    }
    if (state === "sq") {
      if (c === "'" && src[i + 1] === "'") {
        i++;
        continue;
      }
      if (c === "'") state = null;
    }
  }
  if (state !== null) {
    const line = src.slice(0, openedAt).split("\n").length;
    problems.push(`${path}:${line}: a string opened with ${state} is never closed`);
  }
}

const files = readdirSync(".").filter((name) => name.endsWith(".ps1")).sort();
if (files.length === 0) {
  console.error("no .ps1 in the tree: the check would pass on nothing");
  process.exit(1);
}
for (const file of files) scan(file);

if (problems.length > 0) {
  for (const problem of problems) console.error(problem);
  process.exit(1);
}
console.log(`${files.length} scripts clean`);
