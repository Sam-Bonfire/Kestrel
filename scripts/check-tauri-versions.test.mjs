import assert from 'node:assert/strict';
import test from 'node:test';
import {
  findTauriMismatches,
  parseCargoTauriVersions,
  parsePnpmTauriVersions,
} from './check-tauri-versions.mjs';

test('parseCargoTauriVersions extracts tauri and plugins only', () => {
  const lock = [
    '[[package]]',
    'name = "tauri"',
    'version = "2.13.1"',
    '',
    '[[package]]',
    'name = "tauri-plugin-fs"',
    'version = "2.8.0"',
    '',
    '[[package]]',
    'name = "tauri-build"',
    'version = "2.8.1"',
    '',
    '[[package]]',
    'name = "serde"',
    'version = "1.0.219"',
  ].join('\n');

  const parsed = parseCargoTauriVersions(lock);
  assert.deepEqual(parsed.get('api'), ['2.13.1']);
  assert.deepEqual(parsed.get('plugin-fs'), ['2.8.0']);
  assert.equal(parsed.has('tauri-build'), false);
  assert.equal(parsed.has('serde'), false);
});

test('parsePnpmTauriVersions handles quoted and unquoted keys', () => {
  const lock = [
    'packages:',
    "  '@tauri-apps/api@2.13.0':",
    '    resolution: {}',
    "  '@tauri-apps/plugin-http@2.10.0':",
    '    resolution: {}',
    "  '@tauri-apps/cli@2.13.0':",
    '    resolution: {}',
  ].join('\n');

  const parsed = parsePnpmTauriVersions(lock);
  assert.deepEqual(parsed.get('api'), ['2.13.0']);
  assert.deepEqual(parsed.get('plugin-http'), ['2.10.0']);
  assert.equal(parsed.has('cli'), false);
});

test('findTauriMismatches flags major/minor drift and allows patch skew', () => {
  const cargo = new Map([
    ['api', ['2.13.1']],
    ['plugin-fs', ['2.8.0']],
    ['plugin-http', ['2.10.2']],
    ['plugin-opener', ['2.7.3']],
  ]);
  const pnpm = new Map([
    ['api', ['2.13.0']],
    ['plugin-fs', ['2.5.1']],
    ['plugin-http', ['2.10.0']],
    ['plugin-opener', ['2.7.3']],
  ]);

  assert.deepEqual(findTauriMismatches(cargo, pnpm), [
    { name: 'plugin-fs', rust: ['2.8.0'], js: ['2.5.1'] },
  ]);
});

test('findTauriMismatches returns empty array when all versions align', () => {
  const cargo = new Map([
    ['api', ['2.13.1']],
    ['plugin-fs', ['2.8.0']],
  ]);
  const pnpm = new Map([
    ['api', ['2.13.0']],
    ['plugin-fs', ['2.8.1']],
  ]);

  assert.deepEqual(findTauriMismatches(cargo, pnpm), []);
});
