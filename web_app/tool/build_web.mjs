// Builds the web app for a server, as WebAssembly with JavaScript for browsers
// that cannot run it, and refuses a build that lacks one of them or that an open
// page could not tell from the next one.
//
//   node tool/build_web.mjs <version> [flutter build web arguments...]
//   node tool/build_web.mjs --check <build/web>
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const app = resolve(dirname(fileURLToPath(import.meta.url)), '..');

const ENTRYPOINTS = ['main.dart.js', 'main.dart.mjs', 'main.dart.wasm'];

/** Returns what is wrong with the build in `folder`, or null. */
export function problemOf(folder) {
  let file;
  try {
    file = JSON.parse(readFileSync(join(folder, 'version.json'), 'utf8'));
  } catch (error) {
    return `version.json cannot be read: ${error.message}`;
  }
  // The page reads the build number as the time of the build, in UTC.
  if (!/^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(\.\d+)?Z$/.test(file.build_number ?? '')) {
    return `version.json has no build time (build_number is ${JSON.stringify(file.build_number)}). Build with tool/build_web.mjs.`;
  }
  const missing = ENTRYPOINTS.filter((name) => !existsSync(join(folder, name)));
  if (missing.length) {
    return `${missing.join(' and ')} missing. Build with tool/build_web.mjs.`;
  }
  return null;
}

function main([first, ...rest]) {
  if (!first || (first === '--check' && !rest[0])) {
    console.error('Usage: node tool/build_web.mjs <version> [flutter arguments...]');
    console.error('       node tool/build_web.mjs --check <build/web>');
    return 2;
  }
  let folder = join(app, 'build', 'web');
  if (first === '--check') {
    folder = resolve(rest[0]);
  } else {
    const built = new Date().toISOString().replace(/\.\d+Z$/, 'Z');
    const commit = execFileSync('git', ['rev-parse', 'HEAD'], { cwd: app, encoding: 'utf8' }).trim();
    const args = [
      'build', 'web', '--release', '--wasm', '--no-web-resources-cdn',
      `--build-name=${first}`, `--build-number=${built}`,
      `--dart-define=ALERA_WEB_VERSION=${first}`,
      `--dart-define=ALERA_WEB_COMMIT=${commit}`,
      `--dart-define=ALERA_WEB_BUILD_TIME=${built}`,
      ...rest,
    ];
    const windows = process.platform === 'win32';
    // flutter is a batch file on Windows, which only a shell starts.
    execFileSync(windows ? 'flutter.bat' : 'flutter', args, { cwd: app, stdio: 'inherit', shell: windows });
  }
  const problem = problemOf(folder);
  if (problem) {
    console.error(problem);
    return 1;
  }
  console.log(`${folder} is ready to be served.`);
  return 0;
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  process.exit(main(process.argv.slice(2)));
}
