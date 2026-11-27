#!/usr/bin/env python3
"""Verify packaged docs/examples lookup at the executable level.

Pass the Pi 1.0.0 and Rust binary paths. The fixture stages a synthetic
package (README.md, docs/, examples/) and captures each binary's saved
system message from a session file, so no provider or network is needed:
the loopback URL is unreachable, retries are disabled, and the run is
stopped as soon as the system message is on disk. Cases:

- override: PI_PACKAGE_DIR points both binaries at the same staged
  package. Docs sections and login help must match exactly, and the full
  prompt must match after normalizing only the product name (pi-port/pi).
- colocated: the Rust binary sits beside README/docs/examples (Pi's Bun
  layout). The reference is checked in its own installed location.
- bin: the Rust binary sits under bin/ of the package root.
- standalone: the Rust binary alone falls back to the pinned online docs
  for both the prompt and login help. Pi instead emits local paths that
  may not exist (observed against the reference), so this intentional
  divergence is asserted for the Rust binary only.

Token counts use Pi's heuristic (UTF-16 code units, ceil / 4) over the
rendered system prompt, matching src/context.rs message_tokens. Raw and
path/product-normalized counts are printed for every case.
"""

import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

ONLINE_DOCS = "https://github.com/earendil-works/pi/tree/v1.0.0/packages/coding-agent/docs"
ONLINE_PROVIDERS = (
    "https://github.com/earendil-works/pi/blob/v1.0.0/packages/coding-agent/docs/providers.md"
)
ONLINE_MODELS = (
    "https://github.com/earendil-works/pi/blob/v1.0.0/packages/coding-agent/docs/models.md"
)
MODELS = {
    "providers": {
        "local": {
            "api": "openai-completions",
            "baseUrl": "http://127.0.0.1:9/v1",
            "apiKey": "fixture-synthetic",
            "models": [{"id": "small", "contextWindow": 20000, "maxTokens": 1024}],
        }
    }
}
KEYLESS = {
    "providers": {
        "local": {
            "api": "openai-completions",
            "baseUrl": "http://127.0.0.1:9/v1",
            "models": [{"id": "small", "contextWindow": 20000, "maxTokens": 1024}],
        }
    }
}


def tokens(text):
    units = len(text.encode("utf-16-le")) // 2
    return -(-units // 4), units


def stage_package(root):
    (root / "docs").mkdir(parents=True)
    (root / "examples" / "extensions").mkdir(parents=True)
    (root / "README.md").write_text("# staged package-docs fixture\n")
    (root / "docs" / "providers.md").write_text("# providers fixture\n")
    (root / "docs" / "models.md").write_text("# models fixture\n")
    (root / "examples" / "extensions" / "hello.ts").write_text("// fixture\n")
    return root


def capture(binary, root, models=MODELS, env_extra=None, work=None, require_system=True):
    """Run one prompt and return (system message, combined output)."""
    agent = root / "agent"
    work = work or root / "work"
    agent.mkdir(parents=True)
    work.mkdir(parents=True, exist_ok=True)
    (agent / "models.json").write_text(json.dumps(models))
    (agent / "settings.json").write_text(json.dumps({"retry": {"enabled": False}}))
    session = work / f"session-{root.name}.jsonl"
    env = dict(
        os.environ,
        HOME=str(root),
        PI_CODING_AGENT_DIR=str(agent),
        PI_OFFLINE="1",
        PI_SKIP_VERSION_CHECK="1",
    )
    env.pop("PI_PACKAGE_DIR", None)
    if env_extra:
        env.update(env_extra)
    process = subprocess.Popen(
        [
            str(binary), "--provider", "local", "--model", "small",
            "--tools", "read,bash,edit,write", "--no-context-files",
            "--session", str(session), "--mode", "json", "hello",
        ],
        cwd=work, env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
    )
    system = None
    deadline = time.time() + 30
    while time.time() < deadline:
        if session.exists():
            try:
                for line in session.read_text().splitlines():
                    message = (json.loads(line).get("message") or {})
                    if message.get("role") == "system":
                        system = message
                        break
            except (OSError, json.JSONDecodeError):
                pass
        if system or process.poll() is not None:
            break
        time.sleep(0.05)
    if process.poll() is None:
        process.terminate()
        try:
            process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()
    stdout, stderr = process.communicate()
    if require_system:
        assert system is not None, f"no system message in {session}: {stdout} {stderr}"
    return system, stdout + stderr


def rendered(system):
    return "\n\n".join(
        value for value in system["sections"].values() if isinstance(value, str)
    )


def docs_body(system):
    docs = system["sections"]["docs"]
    assert docs.startswith("<docs>\n") and docs.endswith("\n</docs>")
    return docs[len("<docs>\n"):-len("\n</docs>")]


def normalize(text, package_dir):
    """Fold install path and product name so matched layouts compare equal."""
    for variant in {str(package_dir), os.path.realpath(package_dir)}:
        text = text.replace(variant, "$PKG")
    return text.replace("operating inside pi-port,", "operating inside pi,")


def report(label, text, normalized):
    raw_tokens, units = tokens(text)
    norm_tokens, _ = tokens(normalized)
    print(f"{label}: utf16={units} tokens={raw_tokens} normalized_tokens={norm_tokens}")
    return norm_tokens


def login_help(output):
    start = output.find("No API key found for local.")
    assert start >= 0, output[-1000:]
    return output[start:].splitlines()[3:5]


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    reference, candidate = (Path(p).resolve() for p in sys.argv[1:])
    with tempfile.TemporaryDirectory(prefix="pi-package-docs-") as tmp:
        root = Path(tmp)
        package = stage_package(root / "pkg")

        # Explicit override: both binaries share one package path.
        override = {}
        shared_work = root / "shared-work"
        for label, binary in (("Pi override", reference), ("Rust override", candidate)):
            system, _ = capture(
                binary, root / f"run-{label}", env_extra={"PI_PACKAGE_DIR": str(package)},
                work=shared_work,
            )
            override[label] = (docs_body(system), rendered(system))
            report(label, override[label][1], normalize(override[label][1], package))
        assert override["Pi override"][0] == override["Rust override"][0], override
        pi_norm = normalize(override["Pi override"][1], package)
        rust_norm = normalize(override["Rust override"][1], package)
        assert pi_norm == rust_norm, "override prompts differ beyond branding"
        assert f"- Main documentation: {package}/README.md" in override["Rust override"][0]

        # Login help under the same override must also match exactly.
        helps = {}
        for label, binary in (("Pi", reference), ("Rust", candidate)):
            _, output = capture(
                binary, root / f"login-{label}", models=KEYLESS,
                env_extra={"PI_PACKAGE_DIR": str(package)}, require_system=False,
            )
            helps[label] = login_help(output)
        expected = [f"  {package}/docs/providers.md", f"  {package}/docs/models.md"]
        assert helps == {"Pi": expected, "Rust": expected}, helps

        # Colocated Rust binary beside the package files, and bin/ layout.
        colocated = stage_package(root / "colocated")
        shutil.copy2(candidate, colocated / candidate.name)
        system, _ = capture(colocated / candidate.name, root / "run-colocated")
        assert normalize(docs_body(system), colocated) == normalize(
            override["Rust override"][0], package
        )
        report("Rust colocated", rendered(system), normalize(rendered(system), colocated))

        binned = stage_package(root / "binned")
        (binned / "bin").mkdir()
        shutil.copy2(candidate, binned / "bin" / candidate.name)
        system, _ = capture(binned / "bin" / candidate.name, root / "run-bin")
        assert normalize(docs_body(system), binned) == normalize(
            override["Rust override"][0], package
        )
        assert (binned / "README.md").is_file() and (binned / "docs").is_dir()
        report("Rust bin/", rendered(system), normalize(rendered(system), binned))

        # Reference in its own installed (colocated) location.
        system, _ = capture(reference, root / "run-ref-colocated")
        body = docs_body(system)
        readme = next(
            line.split(": ", 1)[1] for line in body.splitlines()
            if line.startswith("- Main documentation: ")
        )
        assert Path(readme).is_file(), readme
        own_package = Path(readme).parent
        assert normalize(body, own_package) == normalize(override["Pi override"][0], package)
        report(
            "Pi colocated (installed)", rendered(system),
            normalize(rendered(system), own_package),
        )

        # Standalone Rust binary: pinned online fallback, no dangling paths.
        alone = root / "alone"
        alone.mkdir()
        shutil.copy2(candidate, alone / candidate.name)
        system, _ = capture(alone / candidate.name, root / "run-standalone")
        assert docs_body(system) == (
            "Pi documentation (read only when the user asks about pi itself, "
            f"its SDK, extensions, themes, skills, or TUI):\n{ONLINE_DOCS}"
        ), docs_body(system)
        report("Rust standalone", rendered(system), rendered(system))
        _, output = capture(
            alone / candidate.name, root / "login-standalone", models=KEYLESS,
            require_system=False,
        )
        assert login_help(output) == [f"  {ONLINE_PROVIDERS}", f"  {ONLINE_MODELS}"]
        # An empty override is ignored like an unset one.
        system, _ = capture(
            alone / candidate.name, root / "run-empty-override",
            env_extra={"PI_PACKAGE_DIR": ""},
        )
        assert ONLINE_DOCS in docs_body(system)
    print("package-docs: all layouts match")


if __name__ == "__main__":
    main()
