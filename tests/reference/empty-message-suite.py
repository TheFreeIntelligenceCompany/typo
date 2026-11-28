#!/usr/bin/env python3
"""Run the pinned empty-message suite against both model SDKs."""

from provider_message_suite import main


if __name__ == "__main__":
    raise SystemExit(main("empty.test.ts", "Sf64ca592bf.json", "tests/reference/empty-message-suite.py"))
