import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const windows = process.platform === 'win32';
const script = fileURLToPath(new URL(windows ? './build-with-gpu.ps1' : './build-with-gpu.sh', import.meta.url));
const args = process.argv.slice(2);
const runner = args[0] === '--runner';
if (runner) args.shift();
// Tauri's prepare command provisions local playback, FFmpeg, and GPU runtimes.
// Pass --bundle to stage runtimes, build onepace-cli, and produce installers.
const result = spawnSync(windows ? 'powershell.exe' : 'sh', [
  ...(windows ? ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File'] : []),
  script, ...args
], { stdio: 'inherit', cwd: runner ? process.cwd() : fileURLToPath(new URL('../', import.meta.url)) });
if (result.error) throw result.error;
process.exitCode = result.status ?? 1;
