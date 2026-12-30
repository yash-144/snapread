import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const SCRIPT_PATH = path.join(ROOT, "scripts/check-version-sync.mjs");

function createFixture(t, overrides = {}) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "snapread-version-sync-"));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));

  const v = {
    pkg: overrides.pkg ?? "0.2.0",
    lockRoot: overrides.lockRoot ?? "0.2.0",
    lockPkg: overrides.lockPkg ?? "0.2.0",
    tauriConf: overrides.tauriConf ?? "0.2.0",
    cargoToml: overrides.cargoToml ?? "0.2.0",
    cargoLock: overrides.cargoLock ?? "0.2.0",
    depVersion: overrides.depVersion ?? "9.9.9",
  };

  fs.mkdirSync(path.join(dir, "src-tauri"), { recursive: true });

  fs.writeFileSync(
    path.join(dir, "package.json"),
    JSON.stringify({ name: "snapread", version: v.pkg }, null, 2),
  );
  fs.writeFileSync(
    path.join(dir, "package-lock.json"),
    JSON.stringify(
      {
        name: "snapread",
        version: v.lockRoot,
        packages: { "": { name: "snapread", version: v.lockPkg } },
      },
      null,
      2,
    ),
  );
  fs.writeFileSync(
    path.join(dir, "src-tauri/tauri.conf.json"),
    JSON.stringify({ productName: "SnapRead", version: v.tauriConf }, null, 2),
  );
  fs.writeFileSync(
    path.join(dir, "src-tauri/Cargo.toml"),
    [
      "[package]",
      'name = "snapread"',
      `version = "${v.cargoToml}"`,
      'edition = "2021"',
      "",
      "[dependencies]",
      `serde = { version = "${v.depVersion}" }`,
      "",
    ].join("\n"),
  );
  fs.writeFileSync(
    path.join(dir, "src-tauri/Cargo.lock"),
    [
      "version = 4",
      "",
      "[[package]]",
      'name = "other-dep"',
      'version = "1.2.3"',
      "",
      "[[package]]",
      'name = "snapread"',
      `version = "${v.cargoLock}"`,
      "",
    ].join("\n"),
  );

  return dir;
}

function runCheck(cwd, args = [], env = {}) {
  const cleanEnv = { ...process.env };
  delete cleanEnv.GITHUB_REF;
  Object.assign(cleanEnv, env);

  return spawnSync(process.execPath, [SCRIPT_PATH, ...args], {
    cwd,
    env: cleanEnv,
    encoding: "utf8",
  });
}

describe("scripts/check-version-sync.mjs", () => {
  it("passes on the real repository manifests", () => {
    const res = runCheck(ROOT);
    assert.equal(res.status, 0, res.stderr || res.stdout);
    assert.match(res.stdout, /All 6 version sources match/);
  });

  it("passes when all 6 manifests are synced (ignoring dependency versions)", (t) => {
    const dir = createFixture(t, { depVersion: "1.0.99" });
    const res = runCheck(dir);
    assert.equal(res.status, 0, res.stderr);
    assert.match(res.stdout, /All 6 version sources match 0\.2\.0\./);
  });

  it("passes when --tag or GITHUB_REF matches manifest versions", (t) => {
    const dir = createFixture(t);

    const byFlag = runCheck(dir, ["--tag", "v0.2.0"]);
    assert.equal(byFlag.status, 0, byFlag.stderr);
    assert.match(byFlag.stdout, /All 7 version sources match 0\.2\.0\./);

    const byRefsFlag = runCheck(dir, ["--tag", "refs/tags/v0.2.0"]);
    assert.equal(byRefsFlag.status, 0, byRefsFlag.stderr);

    const byEnv = runCheck(dir, [], { GITHUB_REF: "refs/tags/v0.2.0" });
    assert.equal(byEnv.status, 0, byEnv.stderr);
    assert.match(byEnv.stdout, /All 7 version sources match 0\.2\.0\./);
  });

  it("fails on --tag or GITHUB_REF mismatch", (t) => {
    const dir = createFixture(t);

    const badFlag = runCheck(dir, ["--tag", "v0.2.1"]);
    assert.equal(badFlag.status, 1);
    assert.match(badFlag.stderr, /git tag \(v0\.2\.1\): expected "0\.2\.0", found "0\.2\.1"/);

    const badEnv = runCheck(dir, [], { GITHUB_REF: "refs/tags/v0.3.0" });
    assert.equal(badEnv.status, 1);
    assert.match(badEnv.stderr, /git tag \(v0\.3\.0\): expected "0\.2\.0", found "0\.3\.0"/);
  });

  it("fails when src-tauri/Cargo.lock drifts", (t) => {
    const dir = createFixture(t, { cargoLock: "0.1.9" });
    const res = runCheck(dir);
    assert.equal(res.status, 1);
    assert.match(res.stderr, /Cargo\.lock.*expected "0\.2\.0", found "0\.1\.9"/);
  });

  it("fails when package.json drifts", (t) => {
    const dir = createFixture(t, { pkg: "0.3.0" });
    const res = runCheck(dir);
    assert.equal(res.status, 1);
    assert.match(res.stderr, /Version mismatch detected:/);
    assert.match(res.stderr, /expected "0\.3\.0", found "0\.2\.0"/);
  });

  it("fails when package-lock.json or tauri.conf.json or Cargo.toml drifts", (t) => {
    const lockDir = createFixture(t, { lockPkg: "0.1.0" });
    const lockRes = runCheck(lockDir);
    assert.equal(lockRes.status, 1);
    assert.match(lockRes.stderr, /packages\[""\].*expected "0\.2\.0", found "0\.1\.0"/);

    const tauriDir = createFixture(t, { tauriConf: "0.2.5" });
    const tauriRes = runCheck(tauriDir);
    assert.equal(tauriRes.status, 1);
    assert.match(tauriRes.stderr, /tauri\.conf\.json.*expected "0\.2\.0", found "0\.2\.5"/);

    const cargoDir = createFixture(t, { cargoToml: "0.2.9" });
    const cargoRes = runCheck(cargoDir);
    assert.equal(cargoRes.status, 1);
    assert.match(cargoRes.stderr, /Cargo\.toml.*expected "0\.2\.0", found "0\.2\.9"/);
  });
});
