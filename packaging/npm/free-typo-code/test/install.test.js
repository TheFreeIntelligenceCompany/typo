"use strict";
const assert = require("node:assert");
const { execFileSync } = require("node:child_process");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const test = require("node:test");
const { install, target } = require("../lib/install.js");
const { writeShim } = require("../lib/postinstall.js");

const scratch = () => fs.mkdtempSync(path.join(os.tmpdir(), "typo-npm-"));

test("picks the release build for the machine", () => {
  assert.equal(target("darwin", "arm64"), "aarch64-apple-darwin");
  assert.equal(target("linux", "x64", "2.35"), "x86_64-unknown-linux-gnu");
  assert.equal(target("linux", "x64", "2.31"), "x86_64-unknown-linux-musl");
  assert.equal(target("linux", "arm64", "2.39"), "aarch64-unknown-linux-gnu");
  assert.equal(target("linux", "arm64", "2.36"), "aarch64-unknown-linux-musl");
  assert.equal(target("linux", "arm64", undefined), "aarch64-unknown-linux-musl");
  assert.equal(target("win32", "x64"), "x86_64-pc-windows-msvc");
  assert.throws(() => target("darwin", "x64"), /no release build/);
});

test("refuses a download that does not match the checksum", async () => {
  const directory = path.join(scratch(), "native");
  await assert.rejects(
    install({ fetchArchive: async () => Buffer.from("tampered"), directories: [directory], triple: "aarch64-apple-darwin" }),
    /Checksum mismatch/,
  );
  assert.ok(!fs.existsSync(directory));
});

test("the shell shim passes arguments and the package directory through", { skip: process.platform === "win32" }, () => {
  const directory = path.join(scratch(), "it's here");
  fs.mkdirSync(path.join(directory, "bin"), { recursive: true });
  fs.writeFileSync(path.join(directory, "bin", "typo"), '#!/bin/sh\necho "$PI_PACKAGE_DIR|$1|$2"\n', { mode: 0o755 });
  const shim = path.join(scratch(), "typo");
  writeShim(directory, shim);
  assert.equal(execFileSync(shim, ["a b", "$HOME"], { encoding: "utf8" }), `${directory}|a b|$HOME\n`);
});
