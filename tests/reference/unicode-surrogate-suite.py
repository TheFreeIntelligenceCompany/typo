#!/usr/bin/env python3
"""Run the pinned Unicode surrogate suite against both model SDKs."""

from provider_message_suite import main


if __name__ == "__main__":
    raise SystemExit(main("unicode-surrogate.test.ts", "Sc9e29edba6.json", "tests/reference/unicode-surrogate-suite.py"))
