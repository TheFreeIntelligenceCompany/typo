# A coding agent small enough to run by the hundred

Typo reads your code, edits files and runs commands, using the model you choose. It is one native binary written in Rust.

{{askagent}}

Or install it yourself with Homebrew:

```sh
brew install TheFreeIntelligenceCompany/tap/free-typo-code
```

Or with npm, which also works on Windows:

```sh
npm i -g free-typo-code
```

[Get started](docs/index.html) · [More install options](docs/index.html#install)

## Memory, size and speed

{{stats}}

{{charts:rss_mib,ready_ms,binary_mb}}

{{method}}

## In your terminal

{{shot:session|typo}}

## What that lets you do

- **Pack sandboxes tighter.** Twenty idle agents use {{fleet:typo:20}} with Typo, {{fleet:pi:20}} with Pi and {{fleet:opencode:20}} with OpenCode.
- **Start agents per task.** An agent is ready in milliseconds, so you can create one for a small job and discard it.
- **Run hundreds on one laptop.** [See how Typo scales](scale.html).

## Where this is going

Models are getting fast enough that the harness around them will be the slow part. We are building Typo for running thousands of them at once. [Read the vision](vision.html).
