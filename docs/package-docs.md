# Pi 1.0.0 documentation in the Rust CLI

The system prompt names the upstream README, documentation and examples. Login help uses the same package directory for `docs/providers.md` and `docs/models.md`.

| Installation | Package directory |
| --- | --- |
| Nonempty `PI_PACKAGE_DIR` | The override, with home expansion and relative paths made absolute |
| Executable beside its README, docs and examples | The executable’s directory |
| Executable in the release archive’s `bin/` | The parent directory containing the complete documentation payload |
| Standalone executable with no documentation | The executable’s directory, as in official Pi 1.0.0 |

The release workflow stages the pinned Pi payload, the project README and both licenses. The archive’s `README.md` is Pi’s documentation. Its `NOTICE` credits Mario Zechner and the Pi contributors and identifies dennisonbertram as the owner of the independent Rust project. [Distribution layout and commands](distribution.md)

## Verification

Run the executable comparison using the official standalone Pi installation and the Rust binary.

```sh
python3 tests/reference/package-docs.py /path/to/pi /path/to/pi-port
```

The fixture captures the system message from a real session and checks login help. It also copies each executable in turn to the same empty directory and runs both from the same working directory. This makes the complete prompt comparable after normalizing the product name. It reports the raw UTF-16 length and Pi’s token estimate, rounded up at one token per four UTF-16 code units. The executable path and working directory affect the raw counts.

On macOS arm64 the standalone comparison measured 716 tokens for Pi and 718 for Rust. The Rust preamble contains five extra UTF-16 code units from the project name. After normalizing the install path and product name, the prompts were byte-for-byte equal and both measured 654 tokens, with either an unset or an empty override.

For packaged artifacts, run `scripts/verify_installed.py` against the archive with `--reference /path/to/pi`. It checks the hashes and attribution, extracts the archive into a clean directory, and compares the installed prompt and login paths. Native artifact results belong to the revision and platform tested.
