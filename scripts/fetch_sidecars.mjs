import { createHash } from "node:crypto";
import { execFileSync } from "node:child_process";
import { createReadStream, createWriteStream } from "node:fs";
import {
  mkdir,
  readFile,
  rename,
  rm,
  stat,
  writeFile,
} from "node:fs/promises";
import path from "node:path";
import { Readable } from "node:stream";
import { pipeline } from "node:stream/promises";
import { fileURLToPath } from "node:url";

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const REPO_ROOT = path.resolve(__dirname, "..");
const MANIFEST_PATH = path.join(
  REPO_ROOT,
  "src-tauri",
  "resources",
  "sidecar_manifest.json",
);
const BINARIES_DIR = path.join(REPO_ROOT, "src-tauri", "binaries");
const DOWNLOAD_TIMEOUT_MS = 180_000;

async function sha256File(filePath) {
  const hash = createHash("sha256");
  await pipeline(createReadStream(filePath), hash);
  return hash.digest("hex");
}

async function exists(filePath) {
  try {
    await stat(filePath);
    return true;
  } catch {
    return false;
  }
}

function resolveTarExecutable() {
  if (process.platform === "win32") {
    const systemRoot = process.env.SystemRoot || "C:\\Windows";
    return path.join(systemRoot, "System32", "tar.exe");
  }
  return "tar";
}

function validateArchiveEntry(entry) {
  if (
    typeof entry !== "string" ||
    entry.length === 0 ||
    entry.startsWith("/") ||
    entry.startsWith("-") ||
    entry.includes("\\") ||
    entry.split("/").includes("..")
  ) {
    throw new Error(`Unsafe archive_entry in sidecar manifest: '${entry}'`);
  }
}

async function downloadToPart(url, partPath) {
  if (typeof url !== "string" || !url.startsWith("https://")) {
    throw new Error(`Refusing non-HTTPS sidecar download URL: '${url}'`);
  }
  const response = await fetch(url, {
    redirect: "follow",
    signal: AbortSignal.timeout(DOWNLOAD_TIMEOUT_MS),
    headers: { "User-Agent": "museum-image-generator-sidecar-fetcher" },
  });
  if (!response.ok || !response.body) {
    throw new Error(`Failed to download ${url}: HTTP ${response.status}`);
  }
  const out = createWriteStream(partPath);
  await pipeline(Readable.fromWeb(response.body), out);
}

function verifyFfmpegLgpl(binaryPath) {
  const output = execFileSync(binaryPath, ["-version"], {
    encoding: "utf8",
    windowsHide: true,
    timeout: 15_000,
  });
  const lower = output.toLowerCase();
  if (!lower.includes("ffmpeg version") || !lower.includes("configuration:")) {
    throw new Error(
      `Unexpected ffmpeg -version banner at ${binaryPath}: missing version or configuration header`,
    );
  }
  const tokens = lower.split(/\s+/);
  if (tokens.includes("--enable-gpl") || tokens.includes("--enable-nonfree")) {
    throw new Error(
      `Refusing non-LGPL ffmpeg binary at ${binaryPath}: found '--enable-gpl' or '--enable-nonfree'`,
    );
  }
}

async function tryVerifyCachedBinary(name, spec, targetPath, stampPath) {
  if (!(await exists(targetPath)) || !(await exists(stampPath))) {
    return false;
  }

  let stamp;
  try {
    stamp = JSON.parse(await readFile(stampPath, "utf8"));
  } catch {
    return false;
  }

  const expectedArchive = spec.sha256.toLowerCase();
  if (
    !stamp ||
    stamp.archiveSha256 !== expectedArchive ||
    typeof stamp.binarySha256 !== "string" ||
    stamp.binarySha256.length !== 64
  ) {
    return false;
  }

  const actualBinaryHash = await sha256File(targetPath);
  if (actualBinaryHash !== stamp.binarySha256) {
    return false;
  }

  if (name === "ffmpeg") {
    verifyFfmpegLgpl(targetPath);
  }
  return true;
}

async function provisionSidecar(name, spec) {
  const targetPath = path.join(BINARIES_DIR, spec.target_binary);
  const stampPath = `${targetPath}.sha256`;

  if (await tryVerifyCachedBinary(name, spec, targetPath, stampPath)) {
    console.log(
      `[sidecars] ${name} already provisioned and SHA-256 verified (${spec.version})`,
    );
    return;
  }

  console.log(`[sidecars] Downloading ${name} (${spec.version})...`);
  const partPath = path.join(BINARIES_DIR, `${spec.target_binary}.download.part`);
  await rm(partPath, { force: true });

  try {
    await downloadToPart(spec.url, partPath);
    const expectedHash = spec.sha256.toLowerCase();
    const actualArchiveHash = await sha256File(partPath);
    if (actualArchiveHash !== expectedHash) {
      throw new Error(
        `SHA-256 mismatch for ${name}: expected ${expectedHash}, got ${actualArchiveHash}`,
      );
    }

    let binarySha256 = actualArchiveHash;

    if (spec.archive_kind === "raw") {
      if (name === "ffmpeg") {
        verifyFfmpegLgpl(partPath);
      }
      await rename(partPath, targetPath);
    } else if (spec.archive_kind === "zip") {
      validateArchiveEntry(spec.archive_entry);
      const extractDir = path.join(BINARIES_DIR, `.extract-${name}`);
      await rm(extractDir, { recursive: true, force: true });
      await mkdir(extractDir, { recursive: true });
      try {
        execFileSync(
          resolveTarExecutable(),
          ["-xf", partPath, "-C", extractDir, "--", spec.archive_entry],
          { windowsHide: true, stdio: "inherit" },
        );
        const extractedBinary = path.join(
          extractDir,
          ...spec.archive_entry.split("/"),
        );
        if (!(await exists(extractedBinary))) {
          throw new Error(
            `Expected archive entry '${spec.archive_entry}' not found after extraction`,
          );
        }
        if (name === "ffmpeg") {
          verifyFfmpegLgpl(extractedBinary);
        }
        binarySha256 = await sha256File(extractedBinary);
        await rename(extractedBinary, targetPath);
      } finally {
        await rm(extractDir, { recursive: true, force: true });
      }
      await rm(partPath, { force: true });
    } else {
      throw new Error(
        `Unsupported archive_kind '${spec.archive_kind}' for ${name}`,
      );
    }

    await writeFile(
      stampPath,
      `${JSON.stringify({ archiveSha256: expectedHash, binarySha256 }, null, 2)}\n`,
      "utf8",
    );
    console.log(
      `[sidecars] Verified ${name} -> ${path.relative(REPO_ROOT, targetPath)}`,
    );
  } catch (err) {
    await rm(partPath, { force: true });
    throw err;
  }
}

async function main() {
  const manifestRaw = await readFile(MANIFEST_PATH, "utf8");
  const manifest = JSON.parse(manifestRaw);
  await mkdir(BINARIES_DIR, { recursive: true });

  for (const [name, spec] of Object.entries(manifest.sidecars)) {
    await provisionSidecar(name, spec);
  }
}

main().catch((err) => {
  console.error(`[sidecars] Provisioning failed:`, err);
  process.exit(1);
});
