#!/usr/bin/env node
/**
 * Zero-dependency Hugging Face -> src-tauri/resources/model_manifest.json sync script.
 *
 * Uses native Node.js 24 APIs (`fetch`, `node:crypto`, `node:fs/promises`) only.
 * Enforces the OSI-permissive license allowlist (MIT, Apache-2.0, BSD-3-Clause),
 * blocks non-commercial models (RMBG-1.4 / RMBG-2.0), computes/verifies SHA-256 digests,
 * and bumps `manifest_version` + `updated_at` only when model entries change.
 *
 * Usage:
 *   node scripts/sync_model_manifest.mjs [--dry-run] [--stream-sha256] [--offline-validate]
 */

import { createHash } from 'node:crypto';
import { readFile, writeFile, mkdir } from 'node:fs/promises';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = resolve(__dirname, '..');
const SOURCES_PATH = resolve(__dirname, 'model_sources.json');
const MANIFEST_PATH = resolve(REPO_ROOT, 'src-tauri/resources/model_manifest.json');

const ALLOWED_LICENSES = new Set(['MIT', 'Apache-2.0', 'BSD-3-Clause']);
const BANNED_MODEL_RE = /rmbg[-_ ]?(1\.4|2\.0)|briaai\/rmbg/i;
const SHA256_HEX_RE = /^[a-f0-9]{64}$/;
const HF_API_BASE = 'https://huggingface.co/api/models';
const HF_RESOLVE_BASE = 'https://huggingface.co';
const USER_AGENT = 'museum-images-generator-manifest-sync/1.0';

/**
 * Normalizes a Hugging Face license tag/string to canonical SPDX identifiers.
 */
function normalizeLicense(raw) {
  if (!raw || typeof raw !== 'string') return null;
  const cleaned = raw.trim().replace(/^license:/i, '').toLowerCase();
  switch (cleaned) {
    case 'mit':
      return 'MIT';
    case 'apache-2.0':
    case 'apache2':
    case 'apache_2.0':
      return 'Apache-2.0';
    case 'bsd-3-clause':
    case 'bsd-3':
      return 'BSD-3-Clause';
    default:
      return raw.trim();
  }
}

/**
 * Enforces commercial-safe OSI license policy and explicit model denylist.
 */
function assertCompliance({ id, name, repo_id, url, license }) {
  const fieldsToScan = [id, name, repo_id, url].filter(Boolean).join(' ');
  if (BANNED_MODEL_RE.test(fieldsToScan)) {
    throw new Error(`Compliance violation: banned non-commercial model detected in "${id}" (${repo_id || url})`);
  }

  const normalized = normalizeLicense(license);
  if (!normalized || !ALLOWED_LICENSES.has(normalized)) {
    throw new Error(
      `Compliance violation: model "${id}" has disallowed license "${license}" (allowed: ${[...ALLOWED_LICENSES].join(', ')})`
    );
  }
  return normalized;
}

/**
 * Validates a manifest object's structure, timestamps, licenses, and SHA-256 digests.
 */
function validateManifest(manifest) {
  if (!manifest || typeof manifest !== 'object') {
    throw new Error('Manifest must be a JSON object');
  }
  if (!Number.isInteger(manifest.manifest_version) || manifest.manifest_version < 1) {
    throw new Error(`Invalid manifest_version: ${manifest.manifest_version}`);
  }
  if (typeof manifest.updated_at !== 'string' || Number.isNaN(Date.parse(manifest.updated_at))) {
    throw new Error(`Invalid ISO-8601 updated_at: ${manifest.updated_at}`);
  }
  if (!Array.isArray(manifest.models) || manifest.models.length === 0) {
    throw new Error('Manifest models must be a non-empty array');
  }

  const seenIds = new Set();
  for (const model of manifest.models) {
    if (!model.id || typeof model.id !== 'string') {
      throw new Error('Every model entry must have a non-empty string id');
    }
    if (seenIds.has(model.id)) {
      throw new Error(`Duplicate model id in manifest: ${model.id}`);
    }
    seenIds.add(model.id);

    assertCompliance(model);

    if (!SHA256_HEX_RE.test(model.sha256 ?? '')) {
      throw new Error(`Model "${model.id}" has invalid sha256: "${model.sha256}"`);
    }
    if (!Number.isInteger(model.size_bytes) || model.size_bytes <= 0) {
      throw new Error(`Model "${model.id}" has invalid size_bytes: ${model.size_bytes}`);
    }
    if (typeof model.url !== 'string' || !model.url.startsWith('https://huggingface.co/')) {
      throw new Error(`Model "${model.id}" has invalid Hugging Face url: "${model.url}"`);
    }
  }
}

/**
 * Fetches JSON from Hugging Face API with basic error reporting.
 */
async function fetchJson(url) {
  const headers = { 'User-Agent': USER_AGENT, Accept: 'application/json' };
  if (process.env.HF_TOKEN) {
    headers.Authorization = `Bearer ${process.env.HF_TOKEN}`;
  }
  const res = await fetch(url, { headers });
  if (!res.ok) {
    throw new Error(`HTTP ${res.status} ${res.statusText} fetching ${url}`);
  }
  return res.json();
}

/**
 * Streams a remote model file and computes its lowercase hex SHA-256 digest & byte length.
 */
async function computeStreamingSha256(url) {
  const headers = { 'User-Agent': USER_AGENT };
  if (process.env.HF_TOKEN) {
    headers.Authorization = `Bearer ${process.env.HF_TOKEN}`;
  }
  const res = await fetch(url, { headers, redirect: 'follow' });
  if (!res.ok || !res.body) {
    throw new Error(`HTTP ${res.status} ${res.statusText} streaming ${url}`);
  }
  const hash = createHash('sha256');
  let sizeBytes = 0;
  for await (const chunk of res.body) {
    hash.update(chunk);
    sizeBytes += chunk.byteLength;
  }
  return { sha256: hash.digest('hex'), sizeBytes };
}

/**
 * Resolves a single curated Hugging Face source into a verified manifest entry.
 */
async function resolveSourceEntry(source, { streamSha256 }) {
  const declaredLicense = assertCompliance(source);

  const repoMeta = await fetchJson(`${HF_API_BASE}/${source.repo_id}`);
  const repoTags = Array.isArray(repoMeta.tags) ? repoMeta.tags : [];
  const cardLicense = repoMeta.cardData?.license;
  const tagLicense = repoTags.find((tag) => typeof tag === 'string' && tag.startsWith('license:'));
  const detectedLicense = normalizeLicense(cardLicense || tagLicense);

  if (detectedLicense && !ALLOWED_LICENSES.has(detectedLicense)) {
    throw new Error(
      `Upstream license mismatch for "${source.id}" (${source.repo_id}): detected "${detectedLicense}" is not OSI-permissive`
    );
  }
  const effectiveLicense = detectedLicense || declaredLicense;

  const parentDir = source.file_path.includes('/')
    ? `/${source.file_path.slice(0, source.file_path.lastIndexOf('/'))}`
    : '';
  const treeUrl = `${HF_API_BASE}/${source.repo_id}/tree/main${parentDir}`;
  const treeEntries = await fetchJson(treeUrl);

  const fileEntry = Array.isArray(treeEntries)
    ? treeEntries.find((item) => item.type === 'file' && item.path === source.file_path)
    : null;

  if (!fileEntry) {
    throw new Error(`File "${source.file_path}" not found in Hugging Face repo "${source.repo_id}"`);
  }

  const downloadUrl = `${HF_RESOLVE_BASE}/${source.repo_id}/resolve/main/${source.file_path}`;
  let sha256 = fileEntry.lfs?.oid ? String(fileEntry.lfs.oid).toLowerCase() : null;
  let sizeBytes = Number(fileEntry.lfs?.size ?? fileEntry.size ?? 0);

  if (streamSha256 || !sha256 || !SHA256_HEX_RE.test(sha256)) {
    console.log(`[sync] Streaming SHA-256 for ${source.id} (${downloadUrl})...`);
    const streamed = await computeStreamingSha256(downloadUrl);
    if (sha256 && SHA256_HEX_RE.test(sha256) && streamed.sha256 !== sha256) {
      throw new Error(
        `SHA-256 mismatch for "${source.id}": LFS OID ${sha256} != streamed ${streamed.sha256}`
      );
    }
    sha256 = streamed.sha256;
    sizeBytes = streamed.sizeBytes;
  }

  const commitSha = typeof repoMeta.sha === 'string' ? repoMeta.sha.slice(0, 12) : 'main';

  return {
    id: source.id,
    name: source.name,
    feature: source.feature,
    version: commitSha,
    format: source.format,
    url: downloadUrl,
    sha256,
    size_bytes: sizeBytes,
    license: effectiveLicense,
    default: Boolean(source.default),
    min_ram_mb: Number(source.min_ram_mb ?? 4096),
  };
}

async function readExistingManifest() {
  try {
    const raw = await readFile(MANIFEST_PATH, 'utf8');
    return JSON.parse(raw);
  } catch (err) {
    if (err && err.code === 'ENOENT') {
      return null;
    }
    throw err;
  }
}

async function main() {
  const args = new Set(process.argv.slice(2));
  const dryRun = args.has('--dry-run');
  const streamSha256 = args.has('--stream-sha256');
  const offlineValidate = args.has('--offline-validate');

  const sourcesConfig = JSON.parse(await readFile(SOURCES_PATH, 'utf8'));
  if (!Array.isArray(sourcesConfig.sources) || sourcesConfig.sources.length === 0) {
    throw new Error('scripts/model_sources.json must contain a non-empty sources array');
  }

  for (const source of sourcesConfig.sources) {
    assertCompliance(source);
  }

  const existing = await readExistingManifest();
  if (offlineValidate) {
    if (!existing) {
      throw new Error(`Manifest not found at ${MANIFEST_PATH}`);
    }
    validateManifest(existing);
    console.log(
      `[sync] Offline validation PASSED: ${existing.models.length} models, manifest_version=${existing.manifest_version}, updated_at=${existing.updated_at}`
    );
    return;
  }

  const resolvedModels = [];
  for (const source of sourcesConfig.sources) {
    const entry = await resolveSourceEntry(source, { streamSha256 });
    resolvedModels.push(entry);
    console.log(
      `[sync] Verified ${entry.id} (${entry.license}, ${(entry.size_bytes / 1_048_576).toFixed(2)} MiB, sha256=${entry.sha256.slice(0, 12)}...)`
    );
  }

  const modelsChanged =
    !existing || JSON.stringify(existing.models) !== JSON.stringify(resolvedModels);

  const nextVersion = existing
    ? modelsChanged
      ? existing.manifest_version + 1
      : existing.manifest_version
    : 1;

  const nextUpdatedAt = modelsChanged || !existing ? new Date().toISOString() : existing.updated_at;

  const nextManifest = {
    manifest_version: nextVersion,
    updated_at: nextUpdatedAt,
    models: resolvedModels,
  };

  validateManifest(nextManifest);

  if (!modelsChanged) {
    console.log(
      `[sync] No changes detected (manifest_version=${nextManifest.manifest_version}, ${nextManifest.models.length} models).`
    );
    return;
  }

  if (dryRun) {
    console.log(
      `[sync] --dry-run: Manifest would update to manifest_version=${nextManifest.manifest_version} (${nextManifest.models.length} models, updated_at=${nextManifest.updated_at}).`
    );
    return;
  }

  await mkdir(dirname(MANIFEST_PATH), { recursive: true });
  await writeFile(MANIFEST_PATH, `${JSON.stringify(nextManifest, null, 2)}\n`, 'utf8');
  console.log(
    `[sync] Wrote ${MANIFEST_PATH} (manifest_version=${nextManifest.manifest_version}, ${nextManifest.models.length} models).`
  );
}

main().catch((err) => {
  console.error(`[sync] ERROR: ${err.message}`);
  process.exit(1);
});
