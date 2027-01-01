import fs from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';

/**
 * Parse Tauri Rust crate versions from Cargo.lock.
 * @param {string} cargoLock
 * @returns {Map<string, string[]>}
 */
export function parseCargoTauriVersions(cargoLock) {
  /** @type {Map<string, string[]>} */
  const versions = new Map();
  const blocks = cargoLock.split('[[package]]');
  for (const block of blocks) {
    const nameMatch = block.match(/^name = "(tauri|tauri-plugin-[a-z0-9-]+)"$/m);
    const versionMatch = block.match(/^version = "(\d+\.\d+\.\d+[^"]*)"$/m);
    if (!nameMatch || !versionMatch) continue;
    const key = nameMatch[1] === 'tauri' ? 'api' : nameMatch[1].replace(/^tauri-plugin-/, 'plugin-');
    const existing = versions.get(key) ?? [];
    if (!existing.includes(versionMatch[1])) {
      existing.push(versionMatch[1]);
    }
    versions.set(key, existing);
  }
  return versions;
}

/**
 * Parse @tauri-apps/api and @tauri-apps/plugin-* versions from pnpm-lock.yaml.
 * @param {string} pnpmLock
 * @returns {Map<string, string[]>}
 */
export function parsePnpmTauriVersions(pnpmLock) {
  /** @type {Map<string, string[]>} */
  const versions = new Map();
  const regex = /^\s{2}'?@tauri-apps\/(api|plugin-[a-z0-9-]+)@(\d+\.\d+\.\d+[^':]*)'?:/gm;
  for (const match of pnpmLock.matchAll(regex)) {
    const key = match[1];
    const version = match[2];
    const existing = versions.get(key) ?? [];
    if (!existing.includes(version)) {
      existing.push(version);
    }
    versions.set(key, existing);
  }
  return versions;
}

/**
 * Return major.minor string for a semver version.
 * @param {string} version
 * @returns {string}
 */
function majorMinor(version) {
  const parts = version.split('.');
  return `${parts[0]}.${parts[1]}`;
}

/**
 * Find major/minor mismatches between Rust Tauri crates and JS @tauri-apps packages.
 * @param {Map<string, string[]>} cargoVersions
 * @param {Map<string, string[]>} pnpmVersions
 * @returns {Array<{ name: string; rust: string[]; js: string[] }>}
 */
export function findTauriMismatches(cargoVersions, pnpmVersions) {
  /** @type {Array<{ name: string; rust: string[]; js: string[] }>} */
  const mismatches = [];
  for (const [key, jsList] of pnpmVersions.entries()) {
    const rustList = cargoVersions.get(key);
    if (!rustList || rustList.length === 0) continue;
    const rustMM = new Set(rustList.map(majorMinor));
    const jsMM = new Set(jsList.map(majorMinor));
    const aligned = rustMM.size === jsMM.size && [...rustMM].every((v) => jsMM.has(v));
    if (!aligned) {
      mismatches.push({ name: key, rust: rustList, js: jsList });
    }
  }
  return mismatches.sort((a, b) => a.name.localeCompare(b.name));
}

/**
 * Verify lockfile Tauri version parity in the given repo root.
 * @param {string} repoRoot
 * @returns {number}
 */
export function runCheck(repoRoot) {
  const cargoLock = fs.readFileSync(path.join(repoRoot, 'Cargo.lock'), 'utf8');
  const pnpmLock = fs.readFileSync(path.join(repoRoot, 'pnpm-lock.yaml'), 'utf8');
  const cargoVersions = parseCargoTauriVersions(cargoLock);
  const pnpmVersions = parsePnpmTauriVersions(pnpmLock);
  const mismatches = findTauriMismatches(cargoVersions, pnpmVersions);

  if (mismatches.length > 0) {
    console.error('Tauri Rust/JS major.minor version mismatches detected:');
    for (const m of mismatches) {
      const rustName = m.name === 'api' ? 'tauri' : `tauri-${m.name}`;
      console.error(`  ${rustName} (${m.rust.join(', ')}) != @tauri-apps/${m.name} (${m.js.join(', ')})`);
    }
    return 1;
  }

  console.log(`Tauri version parity OK (${pnpmVersions.size} JS package(s) checked against Cargo.lock).`);
  return 0;
}

if (process.argv[1] && import.meta.url === pathToFileURL(path.resolve(process.argv[1])).href) {
  const root = process.argv[2] ? path.resolve(process.argv[2]) : process.cwd();
  process.exit(runCheck(root));
}
