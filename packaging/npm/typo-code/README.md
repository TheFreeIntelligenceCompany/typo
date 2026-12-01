# typo-code

[Typo](https://thefreeintelligencecompany.github.io/typo/) is a small, fast coding agent. This package installs its native `typo` program.

```sh
npm i -g typo-code
typo
```

At install time the package downloads the matching build from [GitHub releases](https://github.com/TheFreeIntelligenceCompany/typo/releases) and checks it against a SHA-256 checksum shipped in the package. If install scripts are blocked, the download happens the first time you run `typo`. Only that first run keeps a Node.js launcher beside Typo. (On Windows the launcher is always used.)

Builds: Apple Silicon macOS, Linux (x86-64 and ARM64) and Windows (x86-64).

Upgrade with `npm i -g typo-code@latest`.

MIT licensed.
