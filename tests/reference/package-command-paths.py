#!/usr/bin/env python3
"""Verify the pinned package-command-paths suite against the Rust port.

The suite is async Vitest and imports main()/handlePackageCommand() in-process,
so tests/reference/run-node-suite.mjs cannot drive it. This adapter:

1. verifies the upstream pin and suite content;
2. copies the built upstream tree to an isolated temporary directory;
3. runs the original TypeScript suite as the oracle;
4. replaces only src/main.ts and src/package-manager-cli.ts in that copy with
   shims that spawn the Rust binary and replay stdout/stderr through console;
5. runs the same Vitest suite again against Rust, then verifies the three
   ConfigSelector cases through both production config TUIs and the
   `update --models` case through tests/fixtures/update_models.py;
6. checks the recorded outcomes, or replaces them with --write-report.

No live endpoint, credential, or shared-tree write is used.
"""
import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
HERE = Path(__file__).resolve().parent
SUITE = "packages/coding-agent/test/package-command-paths.test.ts"
PIN = "a13d35a742c6ef8462812a28fbe1d8c8b7431c32"
REPORT = HERE / "upstream-suites/S9ad47f43fb.json"
SHIMS = {
	"packages/coding-agent/src/main.ts": HERE / "package-command-paths-main-shim.ts",
	"packages/coding-agent/src/package-manager-cli.ts": HERE / "package-command-paths-package-manager-cli-shim.ts",
}
CASE_RE = re.compile(r"^[ \t]*it\(\s*(['\"])((?:\\.|(?!\1).)*)\1", re.MULTILINE)
TRUST_EXTENSION = (
	'export default function (pi: any) {\n'
	'\tpi.on("project_trust", () => ({ trusted: "yes" }));\n'
	'}\n'
)
# The pinned tree comes from git, so the generated model catalogs that
# packages/ai imports with `with { type: "json" }` must have been hydrated in
# the built checkout before Vitest can collect the suite.
MODEL_DATA = "packages/ai/src/providers/data/.manifest.json"

TUI_CASES = {
	"cycles project package overrides in config local mode",
	"toggles built-in extensions in config global mode",
	"cycles project built-in extension overrides in config local mode",
}
# The upstream oracle itself fails these two at the pinned revision (render(80)
# truncates the Built-in header, and the in-memory SettingsManager does not
# create project extensions). The equivalent Rust TUI assertions do pass.
BLOCKED_TUI = {
	"toggles built-in extensions in config global mode",
	"cycles project built-in extension overrides in config local mode",
}
FIXTURE_CASE = "refreshes only model catalogs with update --models"
TS_ONLY = {"uses project_trust extensions for package commands"}
SELF_UPDATE = {
	"allows explicit self-update checks when automatic version checks are disabled",
	"retries a transient self-update version check",
	"updates installer-managed Pi through a staged immutable release",
	"rejects a concurrent managed update",
	"rejects forced managed reinstalls",
	"keeps the managed release active when its update fails",
	"keeps npm self-updates non-managed when the managed environment is inherited",
	"uses the current package name when the update check omits packageName",
	"installs the active package name from the update check during self-update",
	"prints a pnpm metadata hint when self-update fails",
	"fails self-update when renamed npm package installation fails",
}


def digest(path: Path) -> str:
	return hashlib.sha256(path.read_bytes()).hexdigest()


def clean_env() -> dict[str, str]:
	env = {key: value for key, value in os.environ.items() if not key.startswith("PI_S9AD_")}
	for key in ("PI_CODING_AGENT_DIR", "PI_CODING_AGENT_SESSION_DIR", "PI_PACKAGE_DIR", "PI_OFFLINE",
	            "PI_SKIP_VERSION_CHECK"):
		env.pop(key, None)
	return env


def execute(argv: list[str], cwd: Path, env: dict[str, str], log: Path, timeout: float) -> tuple[int, float]:
	started = time.monotonic()
	log.parent.mkdir(parents=True, exist_ok=True)
	with log.open("wb") as output:
		try:
			result = subprocess.run(argv, cwd=cwd, env=env, stdout=output, stderr=subprocess.STDOUT,
			                        timeout=timeout)
			return result.returncode, round(time.monotonic() - started, 3)
		except subprocess.TimeoutExpired:
			output.write(b"\nADAPTER TIMEOUT\n")
			return 124, round(time.monotonic() - started, 3)


def capture(argv: list[str], cwd: Path, env: dict[str, str], log: Path, timeout: float) -> tuple[int, str, str, float]:
	started = time.monotonic()
	try:
		result = subprocess.run(argv, cwd=cwd, env=env, capture_output=True, text=True, timeout=timeout)
	except subprocess.TimeoutExpired as error:
		stdout = error.stdout.decode() if isinstance(error.stdout, bytes) else (error.stdout or "")
		stderr = error.stderr.decode() if isinstance(error.stderr, bytes) else (error.stderr or "")
		log.write_text(stdout + stderr + "\nADAPTER TIMEOUT\n")
		return 124, stdout, stderr, round(time.monotonic() - started, 3)
	log.write_text(result.stdout + result.stderr)
	return result.returncode, result.stdout, result.stderr, round(time.monotonic() - started, 3)


def vitest(node: str, copy: Path, output: Path, log: Path, env: dict[str, str]) -> tuple[dict, int, float]:
	code, seconds = execute([
		node, str(copy / "node_modules/vitest/vitest.mjs"), "run", "test/package-command-paths.test.ts",
		"--reporter=json", f"--outputFile={output}",
	], copy / "packages/coding-agent", env, log, 240)
	if not output.exists():
		raise RuntimeError(f"Vitest did not write {output}; see {log}")
	return json.loads(output.read_text()), code, seconds


def results_by_title(data: dict, titles: list[str]) -> dict[str, dict]:
	files = data.get("testResults") or []
	if len(files) != 1:
		raise RuntimeError(f"expected one Vitest file, got {len(files)}")
	rows = files[0].get("assertionResults") or []
	if not rows:
		message = files[0].get("message") or "the file reported no assertion results"
		raise RuntimeError(f"Vitest collected no cases for {SUITE}: {message}")
	unexpected = [row["title"] for row in rows if row["status"] not in ("passed", "failed")]
	if unexpected:
		raise RuntimeError(f"Vitest reported non-executed cases: {unexpected}")
	by_title = {row["title"]: row for row in rows}
	if len(by_title) != len(rows) or set(by_title) != set(titles):
		raise RuntimeError(f"Vitest titles differ from the pinned source: {sorted(set(by_title) ^ set(titles))}")
	return by_title


def failure_text(row: dict) -> str:
	message = "\n".join(row.get("failureMessages") or [])
	message = re.sub(r"\x1b\[[0-9;]*m", "", message)
	lines = [line.strip() for line in message.splitlines() if line.strip()]
	text = lines[0][:500] if lines else "assertion failed"
	# Keep the report repeatable: the suite's temp directories carry a pid-like
	# suffix, and some failures quote one in an ENOENT message.
	text = re.sub(r"[^\s'\"]*pi-package-commands?-[^\s'\"]*", "<tempdir>", text)
	return text


def parse_cases(source: Path) -> list[tuple[int, str]]:
	text = source.read_text()
	cases = [(text[: match.start()].count("\n") + 1, match.group(2))
	         for match in CASE_RE.finditer(text)]
	if len(cases) != 33:
		raise RuntimeError(f"expected 33 literal cases in {source}, found {len(cases)}")
	if len({title for _, title in cases}) != len(cases):
		raise RuntimeError("duplicate case titles in the pinned suite")
	return cases


def project_trust_extension_comparison(pi: Path, rust: Path, work: Path, env: dict[str, str]) -> dict:
	"""Compare the project_trust hook through the public `list` command.

	The pinned case hands an in-process factory to main(), which no CLI can
	accept. An extension in the user settings directory is the production way to
	register the same hook, so run it against both executables and also run an
	extension-free control that must stay untrusted.
	"""
	observations = {}
	for label, binary in (("pi", pi), ("pi-port", rust)):
		for variant, extension in (("hook", True), ("control", False)):
			base = work / f"project-trust-{label}-{variant}"
			agent, project = base / "agent", base / "project"
			(agent / "extensions").mkdir(parents=True)
			(project / ".pi").mkdir(parents=True)
			(project / ".pi/settings.json").write_text(json.dumps({"packages": ["npm:@project/pkg"]}))
			(agent / "settings.json").write_text(json.dumps({"extensions": ["extensions/trust.ts"]})
			                                  if extension else "{}")
			if extension:
				(agent / "extensions/trust.ts").write_text(TRUST_EXTENSION)
			child = dict(env, PI_CODING_AGENT_DIR=str(agent), PI_OFFLINE="1")
			code, out, err, _ = capture([str(binary), "list"], project, child,
			                            work / f"project-trust-{label}-{variant}.log", 60)
			if variant == "hook":
				if code != 0 or "Project packages:" not in out or "npm:@project/pkg" not in out \
						or "No packages installed." in out:
					raise RuntimeError(f"{label} ignored the user project_trust extension: {code} {out!r} {err!r}")
			else:
				if code != 0 or "No packages installed." not in out or "Project packages:" in out:
					raise RuntimeError(f"{label} trusted the project without the extension: {code} {out!r} {err!r}")
			observations[f"{label}-{variant}"] = out.strip().replace("\n", " | ")
	return observations


def rust_reason(title: str, failure: str) -> str:
	if "version check" in title:
		context = "The upstream fixture intercepts the JavaScript process's version lookup. The standalone Rust updater uses its own release endpoint."
	elif "npm" in title or "package name" in title or "pnpm" in title:
		context = "The upstream fixture invokes the npm or pnpm installer. The Rust distribution uses Cargo or its managed release installer."
	else:
		context = "The upstream fixture constructs a JavaScript-managed install. The Rust installer requires its executable under the Rust managed release root. The equivalent staged update is exercised by managed-self-update.py."
	return f"{context} Observed Rust result: {failure}"


def main() -> int:
	parser = argparse.ArgumentParser(description=__doc__)
	parser.add_argument("--upstream", required=True, type=Path, help="pinned built Pi checkout")
	parser.add_argument("--pi", required=True, type=Path, help="official Pi 1.0.0 executable")
	parser.add_argument("--rust", required=True, type=Path, help="Rust pi-port executable")
	parser.add_argument("--artifacts", type=Path, help="optional directory for raw oracle/Rust logs")
	parser.add_argument("--write-report", action="store_true", help="replace the recorded candidate report")
	args = parser.parse_args()

	total_started = time.monotonic()
	upstream = args.upstream.resolve(strict=True)
	rust = args.rust.resolve(strict=True)
	pi = args.pi.resolve(strict=True)
	# Pin and suite integrity.
	revision = subprocess.check_output(["git", "-C", str(upstream), "rev-parse", "HEAD"], text=True).strip()
	if revision != PIN:
		raise SystemExit(f"upstream HEAD {revision} != reviewed pin {PIN}")
	subprocess.run(["git", "-C", str(upstream), "ls-files", "--error-unmatch", "--", SUITE],
	               stdout=subprocess.DEVNULL, check=True)
	if subprocess.run(["git", "-C", str(upstream), "diff", "--quiet", "HEAD", "--", SUITE]).returncode:
		raise SystemExit(f"{SUITE} differs from the pinned checkout")
	if subprocess.run(["git", "-C", str(upstream), "status", "--porcelain", "--", SUITE],
	                  capture_output=True, text=True).stdout:
		raise SystemExit(f"{SUITE} has uncommitted changes")
	source_cases = parse_cases(upstream / SUITE)
	titles = [title for _, title in source_cases]

	pi_version = subprocess.check_output([str(pi), "--version"], text=True).strip()
	if pi_version != "1.0.0":
		raise SystemExit(f"official Pi is {pi_version!r}, expected 1.0.0")
	rust_help = subprocess.check_output([str(rust), "--help"], text=True)
	if "pi-port" not in rust_help:
		raise SystemExit(f"{rust} does not look like the pi-port binary (--help lacks pi-port)")
	if rust.parent.name == "bin" and (rust.parent.parent / ".crates2.json").exists():
		raise SystemExit(f"{rust} is an installed Cargo binary; refusing to run self-update cases")
	if not shutil.which("node"):
		raise SystemExit("node is not on PATH")
	if not (upstream / MODEL_DATA).is_file():
		raise SystemExit(f"{upstream} has no generated model data ({MODEL_DATA}); "
		                 "pass the hydrated built pinned checkout, not the bare source tree")

	expected = {}
	for title in titles:
		if title in TS_ONLY:
			expected[title] = "ts-only"
		elif title == FIXTURE_CASE:
			expected[title] = "verified"
		elif title in TUI_CASES:
			expected[title] = "blocked" if title in BLOCKED_TUI else "verified"
		elif title in SELF_UPDATE:
			expected[title] = "divergent"
		else:
			expected[title] = "verified"
	if set(titles) != set(expected):
		raise SystemExit("reviewed classification does not cover the pinned titles")

	work = Path(tempfile.mkdtemp(prefix="pi-package-command-paths-"))
	copy = work / "upstream"
	artifacts = args.artifacts.resolve() if args.artifacts else None
	if artifacts:
		artifacts.mkdir(parents=True, exist_ok=True)
	try:
		copy_started = time.monotonic()
		if sys.platform == "darwin":
			cloned = subprocess.run(["cp", "-c", "-R", str(upstream), str(copy)],
			                        stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
		else:
			cloned = None
		if cloned is None or cloned.returncode:
			shutil.rmtree(copy, ignore_errors=True)
			shutil.copytree(upstream, copy, symlinks=True)
		copy_seconds = round(time.monotonic() - copy_started, 3)
		if digest(copy / SUITE) != digest(upstream / SUITE):
			raise RuntimeError("isolated copy does not match the pinned suite")

		node = shutil.which("node")
		env = clean_env()
		oracle, oracle_code, oracle_seconds = vitest(
			node, copy, work / "oracle.json", work / "oracle.log", env)
		oracle_rows = results_by_title(oracle, titles)
		if oracle.get("numTotalTests") != len(titles) or oracle.get("numPendingTests") != 0:
			raise RuntimeError(f"oracle total/pending mismatch: {oracle.get('numTotalTests')}/{oracle.get('numPendingTests')}")
		oracle_passed = {title for title, row in oracle_rows.items() if row["status"] == "passed"}
		if oracle_passed != set(titles) - BLOCKED_TUI:
			failed = sorted(set(titles) - oracle_passed)
			raise RuntimeError(f"oracle failures differ from the pinned review: {failed}")

		# Replace only the two entry points in the isolated copy. The test file and
		# all other production sources remain the pinned TypeScript.
		for relative, shim in SHIMS.items():
			shutil.copyfile(shim, copy / relative)
		if digest(copy / SUITE) != digest(upstream / SUITE):
			raise RuntimeError("the pinned suite file changed while installing shims")
		calls = work / "calls.jsonl"
		calls.unlink(missing_ok=True)
		rust_env = dict(env, PI_S9AD_RUST=str(rust), PI_S9AD_CALLS=str(calls))
		rust_results, rust_code, rust_seconds = vitest(
			node, copy, work / "rust.json", work / "rust.log", rust_env)
		rust_rows = results_by_title(rust_results, titles)
		invocations = [json.loads(line) for line in calls.read_text().splitlines() if line.strip()]
		started_args = {tuple(call.get("args", [])) for call in invocations}
		if len(invocations) < 20:
			raise RuntimeError(f"the Rust shim recorded only {len(invocations)} invocations")
		if not any(args[0] == "install" for args in started_args if args):
			raise RuntimeError("the Rust shim never ran install")
		if not any(args[0] == "list" for args in started_args if args):
			raise RuntimeError("the Rust shim never ran list")
		if not any(args[:2] == ("update", "--self") for args in started_args if len(args) >= 2):
			raise RuntimeError("the Rust shim never ran update --self")
		if any("error" in call for call in invocations):
			raise RuntimeError("the Rust shim failed to spawn the binary")
		self_updates = [call for call in invocations if call.get("args", [])[:2] == ["update", "--self"]]
		if len(self_updates) != len(SELF_UPDATE):
			raise RuntimeError(f"expected {len(SELF_UPDATE)} self-update invocations, saw {len(self_updates)}")
		for call in self_updates:
			if call.get("code") != 1 or "cannot self-update" not in call.get("stderr", ""):
				raise RuntimeError(f"self-update did not stop at the Cargo receipt check: {call}")
		trust_hook = project_trust_extension_comparison(pi, rust, work, env)

		# The upstream ModelRuntime.create spy has no Rust equivalent. Verify the
		# production `update --models` path with the existing loopback fixture.
		fixture_code, fixture_out, fixture_err, fixture_seconds = capture(
			[sys.executable, str(ROOT / "tests/fixtures/update_models.py"), str(rust)],
			ROOT, env, work / "fixture.log", 120)
		if fixture_code != 0:
			raise RuntimeError(f"tests/fixtures/update_models.py failed ({fixture_code}): {fixture_out} {fixture_err}")
		config_seconds = 0
		config_hosts = {}
		for label, binary in (("pi", pi), ("rust", rust)):
			code, stdout, stderr, elapsed = capture(
				[sys.executable, str(HERE / "package-command-paths-config.py"), str(binary)],
				ROOT, env, work / f"config-{label}.log", 120)
			config_seconds += elapsed
			try:
				rows = json.loads(stdout)["cases"]
				results = {case["title"]: case for case in rows}
			except (ValueError, KeyError, TypeError) as error:
				raise RuntimeError(f"{label} config returned no results ({code}): {stdout} {stderr}") from error
			if (code or len(rows) != len(TUI_CASES) or set(results) != TUI_CASES
					or not all(case["passed"] for case in rows)):
				raise RuntimeError(f"{label} config failed ({code}): {rows} {stderr}")
			config_hosts[label] = results
		tui = config_hosts["rust"]
		for title, case in tui.items():
			if case["detail"] != config_hosts["pi"][title]["detail"]:
				raise RuntimeError(f"config transition differed: {title}")

		cases = []
		for line, title in source_cases:
			row = rust_rows[title]
			status = expected[title]
			seconds = round((row.get("duration") or 0) / 1000, 3)
			if title in SELF_UPDATE and row["status"] == "passed":
				raise RuntimeError(f"self-update case unexpectedly passed against Rust: {title}")
			if title not in SELF_UPDATE and title not in TUI_CASES and title not in TS_ONLY \
					and title != FIXTURE_CASE and row["status"] != "passed":
				raise RuntimeError(f"reviewed Rust case failed: {title}: {failure_text(row)}")
			entry = {"line": line, "title": title, "status": status, "seconds": seconds}
			if row["status"] != "passed":
				entry["rust_failure"] = failure_text(row)
			if oracle_rows[title]["status"] != "passed":
				entry["oracle_failure"] = failure_text(oracle_rows[title])
			if title in TS_ONLY:
				entry["evidence"] = "tests/reference/package-command-paths.py::project_trust_extension_comparison"
				entry["comparison"] = trust_hook
				entry["reason"] = ("The case hands an in-process extensionFactories callback to main()'s "
				                   "programmatic options; neither executable has a CLI seam for in-process "
				                   "factories, so the literal call cannot reach Rust. The production user-extension "
				                   "path is compared instead: both `pi list` and `pi-port list` print Project "
				                   "packages: npm:@project/pkg when <agent>/extensions/trust.ts answers "
				                   "project_trust, and both print No packages installed. without it.")
			elif title == FIXTURE_CASE:
				entry["evidence"] = "tests/fixtures/update_models.py::update --models"
				entry["reason"] = ("Rust `update --models` refreshes catalogs and prints `Model catalogs refreshed` "
				                   "against a local curl stand-in; the upstream ModelRuntime.create spy is TS-only.")
				entry["seconds"] = fixture_seconds
			elif title in TUI_CASES:
				case = tui[title]
				entry["evidence"] = f"tests/reference/package-command-paths-config.py::{title}"
				entry["seconds"] = case["seconds"]
				if status == "blocked":
					entry["reason"] = (f"Upstream oracle fails this literal case at the pin: {failure_text(oracle_rows[title])}. "
					                   f"Both production config TUIs pass the equivalent transition: {case['detail']}.")
					entry["oracle_failure"] = failure_text(oracle_rows[title])
				else:
					entry["reason"] = ("Both production config TUIs write the same three-state package override: "
					                   f"{case['detail']}.")
			elif status == "verified":
				entry["evidence"] = "tests/reference/package-command-paths.py::main"
			elif status == "divergent":
				failure = failure_text(row)
				entry["evidence"] = "src/packages/self_update.rs::run"
				entry["reason"] = rust_reason(title, failure)
			else:
				raise RuntimeError(f"unexpected status {status} for {title}")
			cases.append(entry)

		if [case["status"] for case in cases] != [expected[title] for _, title in source_cases]:
			raise RuntimeError("internal status mismatch")
		for case in cases:
			evidence = case.get("evidence")
			if evidence and not (ROOT / evidence.split("::")[0]).exists():
				raise RuntimeError(f"missing evidence path: {evidence}")
		counts = Counter(case["status"] for case in cases)
		total_seconds = round(time.monotonic() - total_started, 3)
		report = {
			"suite": SUITE,
			"pin": PIN,
			"argv": ["{python}", "tests/reference/package-command-paths.py", "--upstream", "{upstream}",
			         "--pi", "{pi}", "--rust", "{rust}"],
			"summary": {
				"literal_cases": len(cases),
				"generated_cases": 0,
				"statuses": {
					"verified": counts["verified"],
					"divergent": counts["divergent"],
					"blocked": counts["blocked"],
					"ts-only": counts["ts-only"],
				},
				"oracle": {"passed": len(oracle_passed), "failed": len(titles) - len(oracle_passed),
				           "pending": oracle.get("numPendingTests", 0), "total": oracle.get("numTotalTests")},
				"timings": {
					"copy": copy_seconds,
					"oracle": oracle_seconds,
					"rust_shim": rust_seconds,
					"update_models_fixture": fixture_seconds,
					"config_tui": config_seconds,
					"total": total_seconds,
				},
				"rust_version": subprocess.check_output([str(rust), "--version"], text=True).strip(),
				"pi_version": pi_version,
			},
			"cases": cases,
			"generated_cases": [],
			"notes": [
				"The pinned suite is async Vitest and calls main()/handlePackageCommand() in-process; "
				"tests/reference/run-node-suite.mjs cannot execute it.",
				"Oracle: original TypeScript suite in an isolated copy of the pinned built checkout.",
				"Rust leg: the same suite after replacing only src/main.ts and src/package-manager-cli.ts "
				"with shims that spawn the Rust binary and replay stdout/stderr through console.",
				"The Rust product name is intentionally pi-port; shim output normalizes pi-port to pi so the "
				"pinned help/error assertions exercise the Rust text.",
				"Cases 17-19 construct the upstream TS ConfigSelectorComponent in memory; the public comparison drives "
				"both config TUIs and checks the visible transitions and persisted settings.",
				"Case 15's ModelRuntime.create spy is TS-only; the Rust `update --models` behavior is verified by "
				"tests/fixtures/update_models.py against a local curl stand-in.",
				"Case 9's projectTrustCalled flag cannot become true through the shim (the factory is ignored), "
				"so the observable assertion is that update did not run the untrusted project's npm command.",
				"All 11 self-update invocations exit 1 inside src/packages/self_update.rs::run at the missing "
				"Cargo receipt check, before any cargo or network subprocess, so no live endpoint was used.",
				f"The built checkout must include {MODEL_DATA}; the bare pinned source tree omits the "
				"gitignored generated catalogs that packages/ai imports.",
				"The pinned oracle fails exactly the two built-in selector cases at this revision; they are blocked "
				"rather than claimed verified, while the equivalent public transitions pass on both executables.",
				"33 literal cases, no it.each-generated cases, no skips (numPendingTests=0); no live endpoint, "
				"credential, or shared-tree write was used.",
			],
		}
		if args.write_report:
			REPORT.parent.mkdir(parents=True, exist_ok=True)
			with tempfile.NamedTemporaryFile(mode="w", dir=REPORT.parent, delete=False) as output:
				output.write(json.dumps(report, indent=2) + "\n")
				staged = Path(output.name)
			staged.replace(REPORT)
		else:
			recorded = json.loads(REPORT.read_text())
			fields = ("line", "title", "status", "evidence")
			def outcomes(rows):
				return [tuple(case.get(field) for field in fields) for case in rows]
			if (recorded["pin"] != PIN or recorded["suite"] != SUITE
					or outcomes(recorded["cases"]) != outcomes(cases)
					or recorded["summary"]["oracle"] != report["summary"]["oracle"]):
				raise RuntimeError("package-path results differ from the recorded suite")

		print(f"oracle: {len(oracle_passed)} passed, {len(titles) - len(oracle_passed)} failed, "
		      f"{oracle.get('numPendingTests', 0)} pending (exit {oracle_code})")
		print(f"rust vitest: {sum(row['status'] == 'passed' for row in rust_rows.values())} passed, "
		      f"{sum(row['status'] != 'passed' for row in rust_rows.values())} failed (exit {rust_code})")
		print(f"statuses: {dict(counts)}")
		for case in cases:
			if case["status"] == "divergent":
				print(f"DIVERGENT {case['title']}: {case['rust_failure']}")
			elif case["status"] in ("blocked", "ts-only"):
				print(f"{case['status'].upper()} {case['title']}")
		print(f"report: {REPORT} ({total_seconds}s)")

		if artifacts:
			for name in ("oracle.json", "oracle.log", "rust.json", "rust.log", "calls.jsonl",
			             "fixture.log", "config-pi.log", "config-rust.log"):
				shutil.copyfile(work / name, artifacts / name)
		return 0
	finally:
		shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
	sys.exit(main())
