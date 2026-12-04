/* MV3 entry point: a classic service worker (no `type: module`), so the two
 * shared files are pulled in with importScripts and stay identical to the
 * Firefox build. */
"use strict";

importScripts("core.js", "background.js");
