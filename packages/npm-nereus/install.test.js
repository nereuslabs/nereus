const assert = require("node:assert/strict");
const { execFile } = require("node:child_process");
const { once } = require("node:events");
const { mkdtemp, mkdir, readFile, readdir, rm, writeFile } = require("node:fs/promises");
const { createServer } = require("node:http");
const os = require("node:os");
const path = require("node:path");
const { test } = require("node:test");
const { promisify } = require("node:util");
const { extractArchive } = require("./install.js");

const run = promisify(execFile);

test("extracts the release archive format used by the host", async (t) => {
  const tempDir = await mkdtemp(path.join(os.tmpdir(), "nereus-archive-test-"));
  t.after(() => rm(tempDir, { recursive: true, force: true }));

  const source = path.join(tempDir, "source");
  const dest = path.join(tempDir, "extracted");
  await mkdir(source);
  await mkdir(dest);
  const windows = process.platform === "win32";
  const binary = windows ? "nereus.exe" : "nereus";
  const archive = path.join(tempDir, windows ? "nereus.zip" : "nereus.tar.gz");
  const payload = "release archive fixture\n";
  await writeFile(path.join(source, binary), payload);
  if (windows) {
    await run("tar.exe", ["-a", "-cf", archive, "-C", source, binary]);
  } else {
    await run("tar", ["-czf", archive, "-C", source, binary]);
  }

  extractArchive(archive, dest);
  assert.deepEqual(await readdir(dest), [binary]);
  assert.equal(await readFile(path.join(dest, binary), "utf8"), payload);
});

test("npm install fails if the release is missing or fails SHA-256 verification", { timeout: 60_000 }, async (t) => {
  assert.ok(process.env.npm_execpath, "run via npm run test:installer");
  const tempDir = await mkdtemp(path.join(os.tmpdir(), "nereus-npm-test-"));
  t.after(() => rm(tempDir, { recursive: true, force: true }));

  const requests = [];
  const server = createServer((request, response) => {
    requests.push(request.url);
    if (request.url === "/modified") {
      response.writeHead(200).end("not the pinned release archive");
    } else {
      response.writeHead(404).end();
    }
  });
  server.listen(0, "127.0.0.1");
  t.after(() => new Promise((resolve) => server.close(resolve)));
  await once(server, "listening");
  const origin = `http://127.0.0.1:${server.address().port}`;

  const userConfig = path.join(tempDir, "user.npmrc");
  const globalConfig = path.join(tempDir, "global.npmrc");
  await writeFile(userConfig, "");
  await writeFile(globalConfig, "");
  const npm = [
    process.env.npm_execpath,
    "--offline",
    "--cache", path.join(tempDir, "cache"),
    "--userconfig", userConfig,
    "--globalconfig", globalConfig,
  ];
  const env = { ...process.env };
  delete env.NEREUS_BIN_PATH;
  delete env.NEREUS_LOCAL_BIN;
  delete env.NEREUS_SKIP_DOWNLOAD;
  delete env.NEREUS_DOWNLOAD_URL;

  const { stdout } = await run(process.execPath, [
    ...npm, "pack", "--json", "--ignore-scripts", "--pack-destination", tempDir,
  ], { cwd: __dirname, env });
  const [packed] = JSON.parse(stdout);
  assert.ok(packed.files.some(({ path: file }) => file === "bin/nereus.js"));
  assert.ok(packed.files.some(({ path: file }) => file === "install.js"));
  const packageFile = path.join(tempDir, path.basename(packed.filename));

  for (const [fixture, expected] of [["missing", /HTTP 404/], ["modified", /release SHA-256/]]) {
    const project = path.join(tempDir, fixture);
    await mkdir(project);
    await assert.rejects(run(process.execPath, [
      ...npm, "install", "--foreground-scripts", "--no-audit", "--no-fund", "--no-package-lock",
      packageFile,
    ], {
      cwd: project,
      env: { ...env, NEREUS_DOWNLOAD_URL: `${origin}/${fixture}` },
    }), (error) => {
      assert.equal(error.code, 1, error.stderr);
      assert.match(error.stderr, expected);
      return true;
    });

    const vendor = path.join(project, "node_modules", "@nereuslabs", "nereus", "vendor");
    const remaining = await readdir(vendor).catch((error) => {
      if (error.code === "ENOENT") return [];
      throw error;
    });
    assert.deepEqual(remaining, []);
  }
  assert.deepEqual(requests, ["/missing", "/modified"]);
});
