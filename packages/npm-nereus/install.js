#!/usr/bin/env node

/**
 * Nereus Post-Install Binary Downloader
 *
 * Downloads the precompiled native Nereus binary from GitHub Releases
 * matching the host operating system and CPU architecture into the vendor/ directory.
 *
 * Supported targets:
 *   - darwin-arm64 (Apple Silicon)
 *   - linux-x64    (64-bit Linux)
 *   - win32-x64    (64-bit Windows)
 */

const fs = require("fs");
const path = require("path");
const https = require("https");
const http = require("http");
const { spawnSync } = require("child_process");
const { createHash } = require("crypto");
const { pipeline } = require("stream/promises");
const pkg = require("./package.json");

const REPO = "nereuslabs/nereus";
const VERSION = pkg.version;
const TAG = `v${VERSION}`;

// Update these pins and targets when updating the package version.
const SUPPORTED_TARGETS = {
  "darwin-arm64": {
    ext: "tar.gz",
    bin: "nereus",
    sha256: "73dda425c81e5501c899ebed9974875d529f77dfe80e77601e0dd4e559defc62",
  },
  "linux-x64": {
    ext: "tar.gz",
    bin: "nereus",
    sha256: "2806001de2d86c11ebfecdbb9b9a92d2fb98448a24d43d00f74178f067cc3c11",
  },
  "win32-x64": {
    ext: "zip",
    bin: "nereus.exe",
    sha256: "fd890d077bce40734678a4f1ea7ced9c8c72d4f4a5ddfaef420b32609763e6ad",
  },
};

function getTargetKey() {
  const platform = process.platform;
  const arch = process.arch;
  const key = `${platform}-${arch}`;

  if (SUPPORTED_TARGETS[key]) {
    return key;
  }
  return null;
}

function downloadFile(url, destPath, maxRedirects = 5) {
  return new Promise((resolve, reject) => {
    const source = new URL(url);
    const client = source.protocol === "https:" ? https : http;
    const req = client.get(source, {
      headers: {
        "User-Agent": `@nereuslabs/nereus-installer/${VERSION} (Node.js ${process.version})`,
        Accept: "application/octet-stream",
      },
    }, (res) => {
      if (res.statusCode >= 300 && res.statusCode < 400 && res.headers.location) {
        res.resume();
        if (maxRedirects === 0) {
          reject(new Error("Too many HTTP redirects encountered."));
          return;
        }
        try {
          const redirect = new URL(res.headers.location, source);
          if (source.protocol === "https:" && redirect.protocol !== "https:") {
            throw new Error("The release download redirected away from HTTPS.");
          }
          resolve(downloadFile(redirect, destPath, maxRedirects - 1));
        } catch (error) {
          reject(error);
        }
        return;
      }

      if (res.statusCode !== 200) {
        res.resume();
        reject(new Error(`HTTP ${res.statusCode} ${res.statusMessage || ""}`));
        return;
      }

      resolve(pipeline(res, fs.createWriteStream(destPath)));
    });

    req.on("error", reject);
    req.setTimeout(60_000, () => {
      req.destroy(new Error("Download request timed out after 60 seconds."));
    });
  });
}

async function verifyChecksum(archivePath, expected) {
  const hash = createHash("sha256");
  for await (const chunk of fs.createReadStream(archivePath)) {
    hash.update(chunk);
  }
  if (hash.digest("hex") !== expected) {
    throw new Error("The downloaded archive did not match the release SHA-256.");
  }
}

function extractArchive(archivePath, destDir) {
  const isZip = path.extname(archivePath) === ".zip";
  const systemRoot = process.env.SystemRoot;
  if (isZip && (!systemRoot || !path.isAbsolute(systemRoot))) {
    throw new Error("Windows SystemRoot must be an absolute path to locate the system tar.exe.");
  }
  // Use the Windows archive tool even when Git Bash puts GNU tar first on PATH.
  const tool = isZip ? path.join(systemRoot, "System32", "tar.exe") : "tar";
  const result = spawnSync(tool, [isZip ? "-xf" : "-xzf", archivePath, "-C", destDir], {
    stdio: "inherit",
  });

  if (result.error) {
    throw new Error(`Failed to execute ${tool}: ${result.error.message}`);
  }
  if (result.status !== 0) {
    throw new Error(`${tool} extraction failed with exit code ${result.status}`);
  }
}

/**
 * Copies a local development binary if available.
 */
function tryCopyLocalBinary(vendorDir, binName) {
  const candidateRoots = [
    path.resolve(__dirname, "..", ".."),
    path.resolve(__dirname, "..", "..", ".."),
  ];

  const candidates = [
    process.env.NEREUS_LOCAL_BIN,
  ];

  for (const root of candidateRoots) {
    candidates.push(path.join(root, "target", "release", binName));
    candidates.push(path.join(root, "target", "debug", binName));
  }

  for (const candidate of candidates.filter(Boolean)) {
    if (fs.existsSync(candidate)) {
      const dest = path.join(vendorDir, binName);
      fs.copyFileSync(candidate, dest);
      if (process.platform !== "win32") {
        fs.chmodSync(dest, 0o755);
      }
      console.log(`[nereus] Found local development binary at: ${candidate}`);
      console.log(`[nereus] Copied to: ${dest}`);
      return true;
    }
  }
  return false;
}

async function install() {
  const vendorDir = path.join(__dirname, "vendor");
  const binName = process.platform === "win32" ? "nereus.exe" : "nereus";
  const binaryDest = path.join(vendorDir, binName);

  if (fs.statSync(binaryDest, { throwIfNoEntry: false })?.isFile()) {
    console.log(`[nereus] Native binary already installed at ${binaryDest}`);
    return;
  }
  if (process.env.NEREUS_SKIP_DOWNLOAD === "1" || process.env.NEREUS_SKIP_DOWNLOAD === "true") {
    console.log("[nereus] NEREUS_SKIP_DOWNLOAD is set. Skipping download.");
    return;
  }

  fs.mkdirSync(vendorDir, { recursive: true });
  const targetKey = getTargetKey();
  if (!targetKey) {
    if (tryCopyLocalBinary(vendorDir, binName)) return;
    throw new Error(`Nereus ${TAG} has no prebuilt binary for ${process.platform}-${process.arch}.`);
  }

  const target = SUPPORTED_TARGETS[targetKey];
  const archiveName = `nereus-${TAG}-${targetKey}.${target.ext}`;
  const defaultUrl = `https://github.com/${REPO}/releases/download/${TAG}/${archiveName}`;
  const downloadUrl = process.env.NEREUS_DOWNLOAD_URL || defaultUrl;
  const tempDir = fs.mkdtempSync(path.join(vendorDir, ".install-"));
  const tempArchive = path.join(tempDir, archiveName);

  try {
    console.log(`[nereus] Fetching Nereus ${TAG} for ${targetKey}...`);
    await downloadFile(downloadUrl, tempArchive);
    await verifyChecksum(tempArchive, target.sha256);
    extractArchive(tempArchive, tempDir);

    const extractedBinary = path.join(tempDir, target.bin);
    if (!fs.lstatSync(extractedBinary, { throwIfNoEntry: false })?.isFile()) {
      throw new Error(`The archive did not contain ${target.bin}.`);
    }
    if (process.platform !== "win32") fs.chmodSync(extractedBinary, 0o755);
    fs.renameSync(extractedBinary, binaryDest);
    console.log(`[nereus] Installed ${target.bin} in ${vendorDir}.`);
  } catch (error) {
    if (!tryCopyLocalBinary(vendorDir, target.bin)) {
      throw new Error(`Unable to install Nereus ${TAG} for ${targetKey}: ${error.message}`);
    }
  } finally {
    fs.rmSync(tempDir, { recursive: true, force: true });
  }
}

if (require.main === module) {
  install().catch((err) => {
    console.error(`[nereus] Fatal install error: ${err.message}`);
    process.exit(1);
  });
}

const { resolveBinary } = require("./bin/nereus.js");

module.exports = {
  getTargetKey,
  SUPPORTED_TARGETS,
  downloadFile,
  extractArchive,
  verifyChecksum,
  resolveBinary,
};
