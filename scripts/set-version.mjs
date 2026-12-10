import { readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const args = process.argv.slice(2);

if (args.length === 0 || args.includes("--help")) {
  console.log(`Usage: pnpm set-version <x.y.z>   e.g. pnpm set-version 0.0.1
       pnpm set-version --check        verify every version matches package.json

Updates package.json, src-tauri/tauri.conf.json, every Cargo workspace crate
and its Cargo.lock entry, and the README version badges.`);
  process.exit(args.length === 0 ? 1 : 0);
}

const check = args.includes("--check");
const read = (path) => readFileSync(join(root, path), "utf8");
const current = JSON.parse(read("package.json")).version;
const target = check ? current : args[0].replace(/^v/, "");

if (!/^\d+\.\d+\.\d+$/.test(target)) {
  console.error(`Invalid version "${args[0]}": expected x.y.z.`);
  process.exit(1);
}

// Each target pairs a file with a pattern whose first group is the version.
const targets = [
  ["package.json", /^ {2}"version": "([^"]+)"/m],
  ["src-tauri/tauri.conf.json", /^ {2}"version": "([^"]+)"/m],
  ["README.md", /VERSION-([^-]+)-/],
  ["README.md", /alt="版本：([^"]+)"/],
  ["README.en.md", /VERSION-([^-]+)-/],
  ["README.en.md", /alt="Version: ([^"]+)"/],
];

const workspace = read("src-tauri/Cargo.toml");
const members = [
  ".",
  ...[
    ...(workspace.match(/^members = \[([^\]]*)\]/m)?.[1] ?? "").matchAll(
      /"([^"]+)"/g,
    ),
  ].map((m) => m[1]),
];
for (const member of members) {
  const manifest = join("src-tauri", member, "Cargo.toml");
  const name = read(manifest).match(
    /^\[package\]\s*\r?\nname = "([^"]+)"/m,
  )?.[1];
  if (!name) throw new Error(`${manifest}: [package] name not found`);
  targets.push([
    manifest,
    /^\[package\]\s*\r?\nname = "[^"]+"\r?\nversion = "([^"]+)"/m,
  ]);
  targets.push([
    "src-tauri/Cargo.lock",
    new RegExp(`^name = "${name}"\\r?\\nversion = "([^"]+)"`, "m"),
  ]);
}

const files = new Map();
const mismatched = [];
for (const [path, pattern] of targets) {
  const text = files.get(path) ?? read(path);
  const match = text.match(pattern);
  if (!match) throw new Error(`${path}: version not found (${pattern})`);
  if (match[1] !== target) mismatched.push(`${path}: ${match[1]}`);
  const start = match.index + match[0].indexOf(match[1]);
  files.set(
    path,
    text.slice(0, start) + target + text.slice(start + match[1].length),
  );
}

if (check) {
  if (mismatched.length) {
    console.error(
      `Expected ${target} everywhere, found:\n  ${mismatched.join("\n  ")}`,
    );
    process.exit(1);
  }
  console.log(`All ${targets.length} version fields are ${target}.`);
  process.exit(0);
}

for (const [path, text] of files) writeFileSync(join(root, path), text);
console.log(
  `Set ${targets.length} version fields in ${files.size} files to ${target}.`,
);
