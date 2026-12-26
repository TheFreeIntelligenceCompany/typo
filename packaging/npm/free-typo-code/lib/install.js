"use strict";
// Downloads the release archive for this machine, checks it against the
// checksum shipped in this package, and unpacks it.
const { execFileSync } = require("node:child_process");
const crypto = require("node:crypto");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");

const root = path.join(__dirname, "..");
const { version } = require("../package.json");
const checksums = require("../checksums.json");
const BASE = "https://github.com/TheFreeIntelligenceCompany/typo/releases/download";

function target(platform = process.platform, arch = process.arch, glibc = glibcVersion()) {
  const cpu = { arm64: "aarch64", x64: "x86_64" }[arch];
  if (platform === "darwin" && arch === "arm64") return "aarch64-apple-darwin";
  if (platform === "linux" && cpu) return `${cpu}-unknown-linux-${runsGnuBuild(cpu, glibc) ? "gnu" : "musl"}`;
  if (platform === "win32" && arch === "x64") return "x86_64-pc-windows-msvc";
  throw new Error(`Typo has no release build for ${platform} ${arch}.`);
}

// glibc builds of Node report their runtime version, such as "2.36"; musl builds do not.
function glibcVersion() {
  return process.platform === "linux" ? process.report.getReport().header.glibcVersionRuntime : undefined;
}

// The gnu builds need the glibc of the machine they are built on (distribution.yml). The musl
// builds need none, so older systems get those.
function runsGnuBuild(cpu, glibc) {
  const [major, minor] = (glibc || "0.0").split(".").map(Number);
  return major === 2 && minor >= { x86_64: 35, aarch64: 39 }[cpu];
}

// Inside the package when it is writable, otherwise in the user's cache.
function locations() {
  const cache = process.env.XDG_CACHE_HOME || path.join(os.homedir(), ".cache");
  return [path.join(root, "native"), path.join(cache, "free-typo-code", version)];
}

function program(directory) {
  return path.join(directory, "bin", process.platform === "win32" ? "typo.exe" : "typo");
}

function installed() {
  return locations().find((directory) => fs.existsSync(program(directory)));
}

async function download(url) {
  const response = await fetch(url, { signal: AbortSignal.timeout(300_000) });
  if (!response.ok) throw new Error(`Download failed (${response.status}): ${url}`);
  return Buffer.from(await response.arrayBuffer());
}

function unpack(archive, name, directory) {
  fs.mkdirSync(path.dirname(directory), { recursive: true });
  const staging = fs.mkdtempSync(`${directory}.tmp-`);
  try {
    const file = path.join(staging, name);
    fs.writeFileSync(file, archive);
    const payload = path.join(staging, "payload");
    fs.mkdirSync(payload);
    // `tar` ships with macOS, Linux and Windows 10+, and reads both formats.
    const tar = process.platform === "win32" ? path.join(process.env.SystemRoot, "System32", "tar.exe") : "tar";
    execFileSync(tar, ["-xf", file, "-C", payload, "--strip-components=1"], { stdio: "ignore" });
    try {
      fs.renameSync(payload, directory);
    } catch (error) {
      // Another process finished the same install first.
      if (!fs.existsSync(program(directory))) throw error;
    }
  } finally {
    fs.rmSync(staging, { recursive: true, force: true });
  }
}

/** Returns the unpacked release directory, downloading it if needed. */
async function install({ fetchArchive = download, directories = locations(), triple = target() } = {}) {
  const found = directories.find((directory) => fs.existsSync(program(directory)));
  if (found) return found;
  const extension = triple.includes("windows") ? "zip" : "tar.gz";
  const name = `typo-${version}-${triple}.${extension}`;
  const expected = checksums[name];
  if (!expected) throw new Error(`No checksum is recorded for ${name}.`);
  const archive = await fetchArchive(`${BASE}/freepi-v${version}/${name}`);
  const actual = crypto.createHash("sha256").update(archive).digest("hex");
  if (actual !== expected) throw new Error(`Checksum mismatch for ${name}: expected ${expected}, got ${actual}.`);
  let failure;
  for (const directory of directories) {
    try {
      unpack(archive, name, directory);
      return directory;
    } catch (error) {
      failure = error;
    }
  }
  throw failure;
}

module.exports = { install, installed, program, target, root };
