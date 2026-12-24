"use strict";
const fs = require("node:fs");
const path = require("node:path");
const { install, program, root } = require("./install.js");

const quote = (value) => `'${value.replaceAll("'", `'\\''`)}'`;

// On macOS and Linux, replace the Node.js launcher with a shell script that
// `exec`s the native program, so no Node.js process stays in memory beside it.
function writeShim(directory, file = path.join(root, "bin", "typo")) {
  const script = `#!/bin/sh\nPI_PACKAGE_DIR=${quote(directory)} exec ${quote(program(directory))} "$@"\n`;
  const temporary = `${file}.${process.pid}.tmp`;
  fs.writeFileSync(temporary, script, { mode: 0o755 });
  fs.renameSync(temporary, file);
}

async function main() {
  const directory = await install();
  if (process.platform !== "win32") writeShim(directory);
}

if (require.main === module) {
  main().catch((error) => {
    // Not fatal: the launcher tries again the first time `typo` runs.
    console.warn(`free-typo-code: could not download Typo yet. ${error.message}`);
    // Typo's own update: fail, so that npm puts the working version back.
    if (process.env.TYPO_SELF_UPDATE) process.exitCode = 1;
  });
}

module.exports = { writeShim };
