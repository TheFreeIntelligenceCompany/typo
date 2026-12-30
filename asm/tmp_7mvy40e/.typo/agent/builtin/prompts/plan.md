---
description: Plan a change with you first; nothing is built until you say so
---
Plan this with the user before anything is built: $ARGUMENTS

If that is blank, ask what they want to build or change, and stop.

1. Look at the project first: read the files that matter. For a large project, send scout subagents to look at separate parts at the same time.
2. If an answer would change what gets built, ask it now, at most three questions. Otherwise choose the usual option and say what you chose.
3. Reply with the plan, short enough to read in a minute: what will exist when it is done, the steps in order, which steps can run at the same time in separate subagents and which files each one owns, and how you will check that it works.
4. End by asking whether to build it or change something.

Do not create, edit or delete any file, except a plan file if the user asked for one, until the user agrees. When they do, build it: give independent steps to subagents in parallel, each with its own files and a short role, then run the checks yourself and report the result.
