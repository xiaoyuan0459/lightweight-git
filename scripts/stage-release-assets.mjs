#!/usr/bin/env node
// Stages Tauri build outputs into release-assets/ with stable, versioned names.
//
// Usage:
//   node scripts/stage-release-assets.mjs --platform windows --arch x64
//   node scripts/stage-release-assets.mjs --platform macos --arch aarch64
//   node scripts/stage-release-assets.mjs --platform linux --arch x86_64
//
// Optional flags:
//   --target-dir <dir>  Cargo target release directory (default: target/release)
//   --out <dir>         Staging directory (default: release-assets)

import {
  copyFileSync,
  existsSync,
  mkdirSync,
  readFileSync,
  readdirSync,
  rmSync,
  statSync,
} from 'node:fs';
import { basename, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const repoRoot = resolve(fileURLToPath(new URL('..', import.meta.url)));

function parseArgs(argv) {
  const options = {};
  for (let i = 0; i < argv.length; i += 1) {
    const token = argv[i];
    if (!token.startsWith('--')) {
      throw new Error(`Unexpected argument: ${token}`);
    }
    const key = token.slice(2);
    const value = argv[i + 1];
    if (value === undefined || value.startsWith('--')) {
      throw new Error(`Missing value for --${key}`);
    }
    options[key] = value;
    i += 1;
  }
  return options;
}

const options = parseArgs(process.argv.slice(2));
const platform = options.platform;
const arch = options.arch;

if (!['windows', 'macos', 'linux'].includes(platform)) {
  throw new Error(
    `--platform must be one of windows, macos, linux (got: ${platform ?? 'missing'})`,
  );
}
if (!arch) {
  throw new Error('--arch is required');
}

const targetDir = resolve(repoRoot, options['target-dir'] ?? 'target/release');
const outDir = resolve(repoRoot, options.out ?? 'release-assets');
const { version } = JSON.parse(readFileSync(join(repoRoot, 'package.json'), 'utf8'));
const { productName } = JSON.parse(readFileSync(join(repoRoot, 'src-tauri/tauri.conf.json'), 'utf8'));
const prefix = `lightweight-git-${version}-${platform}-${arch}`;
const bundleArch = platform === 'linux' && arch === 'x86_64' ? 'amd64' : arch;
const stem = `${productName}_${version}_${bundleArch}`;

function isCurrentBundle(name, suffix) {
  if (suffix === '.rpm') {
    return name.startsWith(`${productName}-${version}-`) && name.endsWith(`.${arch}.rpm`);
  }
  if (suffix === '.msi') return name.startsWith(`${stem}_`) && name.endsWith(suffix);
  return name === stem + suffix;
}

function findRootFile(relativePath) {
  const file = join(targetDir, relativePath);
  if (!existsSync(file)) {
    throw new Error(`Missing build output: ${file}`);
  }
  return file;
}

function findBundleFile(relativeDir, suffix, { optional = false } = {}) {
  const dir = join(targetDir, relativeDir);
  if (!existsSync(dir)) {
    if (optional) return null;
    throw new Error(`Missing bundle directory: ${dir}`);
  }
  const matches = readdirSync(dir)
    .filter((name) => isCurrentBundle(name, suffix) && statSync(join(dir, name)).isFile());
  if (optional && matches.length === 0) return null;
  if (matches.length !== 1) {
    throw new Error(`Expected one ${suffix} for ${prefix} in ${dir}, found ${matches.length}`);
  }
  return join(dir, matches[0]);
}

const assets = [];

if (platform === 'windows') {
  assets.push({ source: findRootFile('lightweight-git.exe'), name: `${prefix}.exe` });
  assets.push({
    source: findBundleFile('bundle/nsis', '-setup.exe'),
    name: `${prefix}-setup.exe`,
  });
  assets.push({
    source: findBundleFile('bundle/msi', '.msi'),
    name: `${prefix}.msi`,
  });
} else if (platform === 'macos') {
  assets.push({ source: findRootFile('lightweight-git'), name: prefix });
  assets.push({
    source: findBundleFile('bundle/dmg', '.dmg'),
    name: `${prefix}.dmg`,
  });
} else {
  assets.push({ source: findRootFile('lightweight-git'), name: prefix });
  assets.push({
    source: findBundleFile('bundle/deb', '.deb'),
    name: `${prefix}.deb`,
  });
  const rpm = findBundleFile('bundle/rpm', '.rpm', { optional: true });
  if (rpm) {
    assets.push({ source: rpm, name: `${prefix}.rpm` });
  }
  assets.push({
    source: findBundleFile('bundle/appimage', '.AppImage'),
    name: `${prefix}.AppImage`,
  });
}

rmSync(outDir, { recursive: true, force: true });
mkdirSync(outDir, { recursive: true });

for (const asset of assets) {
  copyFileSync(asset.source, join(outDir, asset.name));
  console.log(`${basename(asset.source)} -> ${asset.name}`);
}

console.log(`Staged ${assets.length} release asset(s) in ${outDir}`);
