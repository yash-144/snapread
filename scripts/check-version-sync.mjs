#!/usr/bin/env node
import fs from "node:fs";
import path from "node:path";
import process from "node:process";

const ROOT = process.cwd();
const SEMVER_RE = /^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?$/;

function readText(relPath) {
  const fullPath = path.join(ROOT, relPath);
  if (!fs.existsSync(fullPath)) {
    throw new Error(`Missing required file: ${relPath}`);
  }
  return fs.readFileSync(fullPath, "utf8");
}

function readJson(relPath) {
  try {
    return JSON.parse(readText(relPath));
  } catch (err) {
    throw new Error(`Failed to parse ${relPath}: ${err.message}`);
  }
}

function extractCargoTomlVersion(relPath) {
  const content = readText(relPath);
  const lines = content.split(/\r?\n/);
  let inPackage = false;

  for (const rawLine of lines) {
    const line = rawLine.trim();
    if (line.startsWith("[") && line.endsWith("]")) {
      inPackage = line === "[package]";
      continue;
    }
    if (!inPackage || line.startsWith("#")) {
      continue;
    }
    const match = line.match(/^version\s*=\s*"([^"]+)"/);
    if (match) {
      return match[1];
    }
  }

  throw new Error(`Could not find [package].version in ${relPath}`);
}

function extractCargoLockVersion(relPath, packageName) {
  const content = readText(relPath);
  const blocks = content.split(/^\[\[package\]\]\s*$/m).slice(1);

  for (const block of blocks) {
    const nameMatch = block.match(/^name\s*=\s*"([^"]+)"/m);
    if (!nameMatch || nameMatch[1] !== packageName) {
      continue;
    }
    const versionMatch = block.match(/^version\s*=\s*"([^"]+)"/m);
    if (!versionMatch) {
      throw new Error(`Found [[package]] "${packageName}" without version in ${relPath}`);
    }
    return versionMatch[1];
  }

  throw new Error(`Could not find [[package]] "${packageName}" in ${relPath}`);
}

function extractTagVersion(args) {
  const tagFlagIdx = args.indexOf("--tag");
  if (tagFlagIdx !== -1) {
    const raw = args[tagFlagIdx + 1];
    if (!raw) {
      throw new Error("--tag flag requires a value (e.g. --tag v0.2.0)");
    }
    return raw.startsWith("refs/tags/") ? raw.slice("refs/tags/".length) : raw;
  }

  const githubRef = process.env.GITHUB_REF || "";
  if (githubRef.startsWith("refs/tags/v")) {
    return githubRef.slice("refs/tags/".length);
  }

  return null;
}

function main() {
  const checks = [];

  const pkg = readJson("package.json");
  checks.push(["package.json", pkg.version]);

  const lock = readJson("package-lock.json");
  checks.push(["package-lock.json (root)", lock.version]);
  checks.push(['package-lock.json (packages[""])', lock.packages?.[""]?.version]);

  const tauriConf = readJson("src-tauri/tauri.conf.json");
  checks.push(["src-tauri/tauri.conf.json", tauriConf.version]);

  checks.push(["src-tauri/Cargo.toml", extractCargoTomlVersion("src-tauri/Cargo.toml")]);
  checks.push([
    'src-tauri/Cargo.lock (name = "snapread")',
    extractCargoLockVersion("src-tauri/Cargo.lock", "snapread"),
  ]);

  const tag = extractTagVersion(process.argv.slice(2));
  if (tag !== null) {
    const normalizedTag = tag.startsWith("v") ? tag.slice(1) : tag;
    checks.push([`git tag (${tag})`, normalizedTag]);
  }

  const errors = [];
  for (const [source, version] of checks) {
    if (typeof version !== "string" || version.length === 0) {
      errors.push(`${source}: missing version`);
    } else if (!SEMVER_RE.test(version)) {
      errors.push(`${source}: invalid semver "${version}"`);
    }
  }

  const expected = checks[0][1];
  for (const [source, version] of checks.slice(1)) {
    if (version !== expected) {
      errors.push(`${source}: expected "${expected}", found "${version}"`);
    }
  }

  const pad = Math.max(...checks.map(([label]) => label.length));
  console.log("SnapRead version sync check:");
  for (const [label, version] of checks) {
    const ok = version === expected && typeof version === "string" && SEMVER_RE.test(version);
    console.log(`  ${ok ? "OK  " : "FAIL"} ${label.padEnd(pad)}  ${version ?? "<missing>"}`);
  }

  if (errors.length > 0) {
    console.error("\nVersion mismatch detected:");
    for (const err of errors) {
      console.error(`  - ${err}`);
    }
    process.exit(1);
  }

  console.log(`\nAll ${checks.length} version sources match ${expected}.`);
}

try {
  main();
} catch (err) {
  console.error(`Version check failed: ${err.message}`);
  process.exit(1);
}
