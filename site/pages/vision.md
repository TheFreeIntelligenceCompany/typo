# Vision

**Soon, language models will be extremely fast, and we will run thousands of harnesses at once.**

## Why the harness will matter

The harness is the program around a model: it holds the conversation, runs tools and decides what happens next. Today people wait mostly for the model, so a slow, heavy harness goes unnoticed.

We think that is temporary. When a model answers thousands of tokens a second, the time to start an agent and run each step becomes the wait you feel. When one job is split across thousands of agents, memory per agent decides what the job costs.

## What we want

- An agent that starts as cheaply as any other command-line program.
- Thousands of agents working across sandboxes and machines.
- Agents that talk to each other and split up large jobs themselves.
- A harness you can build into your own software.

## Where we are

| Today | Next |
|---|---|
| A fast, small agent for macOS, Linux and Windows | A leaner build for sandboxes, without Node.js |
| Subagents and messaging on one machine | Messaging between agents on different machines |
| A Rust library, plus RPC for other languages | Native libraries for TypeScript, Python and C |

The items under "Next" are plans. They are not available yet.
