const assert = require("node:assert/strict");
const { execFile } = require("node:child_process");
const { access, mkdir, mkdtemp, rm, writeFile } = require("node:fs/promises");
const os = require("node:os");
const path = require("node:path");
const { promisify } = require("node:util");
const { getTargetKey } = require("./install.js");
const { name, version } = require("./package.json");

const run = promisify(execFile);

async function smoke() {
  assert.ok(process.env.npm_execpath, "run via npm run test:release");
  const target = getTargetKey();
  assert.ok(target, "the host must match a published release archive");
  if (process.argv[2]) assert.equal(target, process.argv[2]);

  const tempDir = await mkdtemp(path.join(process.env.RUNNER_TEMP || os.tmpdir(), "nereus-release-install-"));
  try {
    const userConfig = path.join(tempDir, "user.npmrc");
    const globalConfig = path.join(tempDir, "global.npmrc");
    await writeFile(userConfig, "");
    await writeFile(globalConfig, "");
    const env = { ...process.env };
    for (const key of ["NEREUS_BIN_PATH", "NEREUS_LOCAL_BIN", "NEREUS_SKIP_DOWNLOAD", "NEREUS_DOWNLOAD_URL"]) {
      delete env[key];
    }

    const npm = (cwd, args) => run(process.execPath, [
      process.env.npm_execpath,
      "--offline",
      "--cache", path.join(tempDir, "cache"),
      "--userconfig", userConfig,
      "--globalconfig", globalConfig,
      ...args,
    ], { cwd, env });

    const { stdout: packOutput } = await npm(__dirname, [
      "pack", "--json", "--ignore-scripts", "--pack-destination", tempDir,
    ]);
    const [packed] = JSON.parse(packOutput);
    const archive = path.join(tempDir, path.basename(packed.filename));
    const project = path.join(tempDir, "project");
    await mkdir(project);
    await writeFile(path.join(project, "package.json"), JSON.stringify({
      name: "nereus-install-smoke", version: "0.0.0", private: true,
    }));

    const { stdout: installOutput } = await npm(project, [
      "install", "--foreground-scripts", "--no-audit", "--no-fund", "--no-package-lock", archive,
    ]);
    process.stdout.write(installOutput);
    assert.ok(installOutput.includes(`Fetching Nereus v${version} for ${target}`));
    assert.ok(!installOutput.includes("Found local development binary"));

    const modules = path.join(project, "node_modules");
    const windows = process.platform === "win32";
    const binary = path.join(modules, name, "vendor", windows ? "nereus.exe" : "nereus");
    const launcher = path.join(modules, ".bin", windows ? "nereus.cmd" : "nereus");
    await access(launcher);
    const expected = `nereus ${version}`;
    const { stdout: binaryVersion } = await run(binary, ["--version"], { cwd: project, env });
    assert.equal(binaryVersion.trim(), expected);
    const { stdout: launcherVersion } = await npm(project, ["exec", "--", "nereus", "--version"]);
    assert.equal(launcherVersion.trim(), expected);
    console.log(`${target}: verified native and npm launcher versions (${expected})`);
  } finally {
    await rm(tempDir, { recursive: true, force: true });
  }
}

smoke().catch((error) => {
  console.error(error.stderr || error);
  process.exitCode = 1;
});
