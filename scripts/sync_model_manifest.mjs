#!/usr/bin/env node
/**
 * Zero-dependency Hugging Face -> src-tauri/resources/model_manifest.json sync script.
 *
 * Uses native Node.js APIs (`fetch`, `node:crypto`, `node:fs/promises`) only.
 * Combines stable pinned default seeds with dynamic Hugging Face Hub API discovery
 * (`https://huggingface.co/api/models`) across upscale, remove_bg, erase_object,
 * yt_face_scoring, and yt_context_vlm.
 *
 * Security & Compliance gates (`security-ai.md`):
 * - OSI-permissive license allowlist only (MIT, Apache-2.0, BSD-3-Clause)
 * - Explicit exclusion of non-commercial models (RMBG-1.4 / RMBG-2.0)
 * - Local desktop size/VRAM cap (<= 2 GiB file, min_ram_mb <= 4096)
 * - Verified 64-char lowercase hex SHA-256 digest required (unverified candidates skipped)
 * - Stable default model IDs preserved across syncs
 *
 * Usage:
 *   node scripts/sync_model_manifest.mjs [--dry-run] [--stream-sha256] [--offline-validate] [--no-discover]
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
const BANNED_MODEL_RE = /rmbg[-_ ]?(1\.4|2\.0)|briaai\/rmbg|cc-by-nc|non[-_ ]?commercial/i;
const SHA256_HEX_RE = /^[a-f0-9]{64}$/;
const SAFE_ID_RE = /^[A-Za-z0-9_-]{1,128}$/;
const SAFE_FILENAME_RE = /^[A-Za-z0-9._-]{1,128}$/;
const HF_API_BASE = 'https://huggingface.co/api/models';
const HF_RESOLVE_BASE = 'https://huggingface.co';
const USER_AGENT = 'museum-images-generator-manifest-sync/2.0';
const DEFAULT_MAX_SIZE_BYTES = 2 * 1024 * 1024 * 1024; // 2 GiB (<= 4 GB VRAM / 8 GB RAM target)
const MIN_DISCOVERED_SIZE_BYTES = 100 * 1024; // 100 KiB minimum to skip toy/stub files
const DEFAULT_MAX_MIN_RAM_MB = 4096;
const DISCOVERY_SEARCH_LIMIT = 10;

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
 * Extracts normalized SPDX license from Hugging Face repo metadata.
 */
function extractRepoLicense(repoMeta) {
  const cardLicense = repoMeta?.cardData?.license;
  const repoTags = Array.isArray(repoMeta?.tags) ? repoMeta.tags : [];
  const tagLicense = repoTags.find((tag) => typeof tag === 'string' && tag.startsWith('license:'));
  return normalizeLicense(cardLicense || tagLicense);
}

/**
 * Returns true if any identifier/tag/URL matches the non-commercial denylist.
 */
function isBanned(fields) {
  const joined = fields.filter(Boolean).join(' ');
  return BANNED_MODEL_RE.test(joined);
}

/**
 * Enforces commercial-safe OSI license policy and explicit model denylist.
 */
function assertCompliance({ id, name, repo_id, url, license }) {
  if (isBanned([id, name, repo_id, url])) {
    throw new Error(
      `Compliance violation: banned non-commercial model detected in "${id}" (${repo_id || url})`
    );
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
 * Converts a repo/file stem into a safe manifest ID (`[A-Za-z0-9_-]`, <= 128 chars).
 */
function toSafeModelId(raw) {
  const cleaned = String(raw)
    .toLowerCase()
    .replace(/\.(onnx|gguf)$/i, '')
    .replace(/[^a-z0-9_-]+/g, '-')
    .replace(/^-+|-+$/g, '')
    .replace(/-{2,}/g, '-')
    .slice(0, 128);
  return cleaned;
}

function resolveFeatureMaxSizeBytes(feature, maxSizeBytes, featureMaxSizeBytes) {
  const override = featureMaxSizeBytes?.[feature];
  return Number.isInteger(override) && override > 0 ? override : maxSizeBytes;
}

/**
 * Validates a manifest object's structure, timestamps, licenses, size caps, and SHA-256 digests.
 */
function validateManifest(
  manifest,
  { maxSizeBytes = DEFAULT_MAX_SIZE_BYTES, featureMaxSizeBytes = {} } = {}
) {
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
    if (!model.id || typeof model.id !== 'string' || !SAFE_ID_RE.test(model.id)) {
      throw new Error(`Invalid model id in manifest: "${model.id}"`);
    }
    if (seenIds.has(model.id)) {
      throw new Error(`Duplicate model id in manifest: ${model.id}`);
    }
    seenIds.add(model.id);

    assertCompliance(model);

    const effectiveCap = resolveFeatureMaxSizeBytes(
      model.feature,
      maxSizeBytes,
      featureMaxSizeBytes
    );
    if (!SHA256_HEX_RE.test(model.sha256 ?? '')) {
      throw new Error(`Model "${model.id}" has invalid sha256: "${model.sha256}"`);
    }
    if (!Number.isInteger(model.size_bytes) || model.size_bytes <= 0) {
      throw new Error(`Model "${model.id}" has invalid size_bytes: ${model.size_bytes}`);
    }
    if (model.size_bytes > effectiveCap) {
      throw new Error(
        `Model "${model.id}" exceeds desktop size cap (${model.size_bytes} > ${effectiveCap})`
      );
    }
    if (typeof model.url !== 'string' || !model.url.startsWith('https://huggingface.co/')) {
      throw new Error(`Model "${model.id}" has invalid Hugging Face url: "${model.url}"`);
    }

    if (model.companions !== undefined) {
      if (!Array.isArray(model.companions)) {
        throw new Error(`Model "${model.id}" companions must be an array`);
      }
      const seenCompanions = new Set();
      for (const comp of model.companions) {
        if (
          !comp?.filename ||
          typeof comp.filename !== 'string' ||
          !SAFE_FILENAME_RE.test(comp.filename) ||
          comp.filename.includes('..')
        ) {
          throw new Error(`Model "${model.id}" has invalid companion filename: "${comp?.filename}"`);
        }
        if (seenCompanions.has(comp.filename)) {
          throw new Error(`Model "${model.id}" has duplicate companion: "${comp.filename}"`);
        }
        seenCompanions.add(comp.filename);
        if (!SHA256_HEX_RE.test(comp.sha256 ?? '')) {
          throw new Error(`Model "${model.id}" companion "${comp.filename}" has invalid sha256`);
        }
        if (!Number.isInteger(comp.size_bytes) || comp.size_bytes <= 0 || comp.size_bytes > effectiveCap) {
          throw new Error(
            `Model "${model.id}" companion "${comp.filename}" size (${comp.size_bytes}) violates cap (${effectiveCap})`
          );
        }
        if (typeof comp.url !== 'string' || !comp.url.startsWith('https://huggingface.co/')) {
          throw new Error(`Model "${model.id}" companion "${comp.filename}" has invalid Hugging Face url`);
        }
      }
    }
  }
}

/**
 * Fetches JSON from Hugging Face API with bounded error reporting.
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

async function resolveRemoteFile(
  { id, repo_id, file_path, license },
  { streamSha256, maxSizeBytes }
) {
  const declaredLicense = assertCompliance({ id, name: id, repo_id, url: '', license });
  const repoMeta = await fetchJson(`${HF_API_BASE}/${repo_id}`);
  const detectedLicense = extractRepoLicense(repoMeta);
  if (detectedLicense && !ALLOWED_LICENSES.has(detectedLicense)) {
    throw new Error(
      `Upstream license mismatch for "${id}" (${repo_id}): detected "${detectedLicense}" is not OSI-permissive`
    );
  }
  const effectiveLicense = detectedLicense || declaredLicense;
  const parentDir = file_path.includes('/')
    ? `/${file_path.slice(0, file_path.lastIndexOf('/'))}`
    : '';
  const treeEntries = await fetchJson(`${HF_API_BASE}/${repo_id}/tree/main${parentDir}`);
  const fileEntry = Array.isArray(treeEntries)
    ? treeEntries.find((item) => item.type === 'file' && item.path === file_path)
    : null;
  if (!fileEntry) {
    throw new Error(`File "${file_path}" not found in Hugging Face repo "${repo_id}"`);
  }
  const downloadUrl = `${HF_RESOLVE_BASE}/${repo_id}/resolve/main/${file_path}`;
  let sha256 = fileEntry.lfs?.oid ? String(fileEntry.lfs.oid).toLowerCase() : null;
  let sizeBytes = Number(fileEntry.lfs?.size ?? fileEntry.size ?? 0);
  if (streamSha256 || !sha256 || !SHA256_HEX_RE.test(sha256)) {
    console.log(`[sync] Streaming SHA-256 for ${id} (${downloadUrl})...`);
    const streamed = await computeStreamingSha256(downloadUrl);
    if (sha256 && SHA256_HEX_RE.test(sha256) && streamed.sha256 !== sha256) {
      throw new Error(`SHA-256 mismatch for "${id}": LFS OID ${sha256} != streamed ${streamed.sha256}`);
    }
    sha256 = streamed.sha256;
    sizeBytes = streamed.sizeBytes;
  }
  if (sizeBytes <= 0 || sizeBytes > maxSizeBytes) {
    throw new Error(`Seed model "${id}" size (${sizeBytes} bytes) violates cap (${maxSizeBytes} bytes)`);
  }
  const commitSha = typeof repoMeta.sha === 'string' ? repoMeta.sha.slice(0, 12) : 'main';
  return { downloadUrl, sha256, sizeBytes, effectiveLicense, commitSha };
}

/**
 * Resolves a pinned default seed entry into a verified manifest entry.
 */
async function resolveSeedEntry(source, { streamSha256, maxSizeBytes, featureMaxSizeBytes }) {
  const effectiveCap = resolveFeatureMaxSizeBytes(
    source.feature,
    maxSizeBytes,
    featureMaxSizeBytes
  );
  const primary = await resolveRemoteFile(source, { streamSha256, maxSizeBytes: effectiveCap });
  const entry = {
    id: source.id,
    name: source.name,
    feature: source.feature,
    version: primary.commitSha,
    format: source.format,
    url: primary.downloadUrl,
    sha256: primary.sha256,
    size_bytes: primary.sizeBytes,
    license: primary.effectiveLicense,
    default: Boolean(source.default),
    min_ram_mb: Number(source.min_ram_mb ?? 4096),
  };

  if (Array.isArray(source.companions) && source.companions.length > 0) {
    entry.companions = [];
    for (const comp of source.companions) {
      const resolved = await resolveRemoteFile(
        {
          id: `${source.id}/${comp.filename}`,
          repo_id: comp.repo_id,
          file_path: comp.file_path,
          license: comp.license,
        },
        { streamSha256, maxSizeBytes: effectiveCap }
      );
      entry.companions.push({
        filename: comp.filename,
        url: resolved.downloadUrl,
        sha256: resolved.sha256,
        size_bytes: resolved.sizeBytes,
      });
    }
  }

  return entry;
}

/**
 * Picks the best matching model weight file from a Hugging Face repo file tree.
 * Skips any file missing a verified 64-char hex LFS SHA-256 or exceeding the desktop size cap.
 */
function pickBestCandidateFile(
  treeEntries,
  { format, filePreference, excludeRegexes, maxSizeBytes }
) {
  if (!Array.isArray(treeEntries)) return null;
  const ext = `.${format.toLowerCase()}`;
  const prefs = (filePreference ?? []).map((p) => p.toLowerCase());

  const valid = treeEntries
    .filter((item) => {
      if (item.type !== 'file' || typeof item.path !== 'string') return false;
      const lower = item.path.toLowerCase();
      if (!lower.endsWith(ext)) return false;
      if (excludeRegexes?.some((re) => re.test(item.path))) return false;
      // Skip multi-part mmproj sidecars for GGUF VLM main weight discovery.
      if (format === 'gguf' && lower.includes('mmproj')) return false;
      const sha256 = item.lfs?.oid ? String(item.lfs.oid).toLowerCase() : '';
      if (!SHA256_HEX_RE.test(sha256)) return false;
      const sizeBytes = Number(item.lfs?.size ?? item.size ?? 0);
      return sizeBytes >= MIN_DISCOVERED_SIZE_BYTES && sizeBytes <= maxSizeBytes;
    })
    .map((item) => {
      const lower = item.path.toLowerCase();
      let score = 0;
      for (let i = 0; i < prefs.length; i += 1) {
        if (lower.includes(prefs[i])) {
          score += (prefs.length - i) * 10;
        }
      }
      const sizeBytes = Number(item.lfs?.size ?? item.size ?? 0);
      return {
        path: item.path,
        sha256: String(item.lfs.oid).toLowerCase(),
        sizeBytes,
        score,
      };
    })
    .sort((a, b) => b.score - a.score || a.sizeBytes - b.sizeBytes);

  return valid[0] ?? null;
}

/**
 * Dynamically discovers compliant local AI models from the Hugging Face Hub API
 * for a single feature category.
 */
async function discoverFeatureModels(
  querySpec,
  { seenIds, seenUrls, seenRepos, seenSha256, maxSizeBytes, maxMinRamMb }
) {
  const discovered = [];
  const limit = Number(querySpec.max_discovered ?? 1);
  if (limit <= 0) return discovered;

  const searchTerms = Array.isArray(querySpec.search) ? querySpec.search : [querySpec.search];
  const excludeRegexes = Array.isArray(querySpec.exclude_patterns)
    ? querySpec.exclude_patterns.map((pat) => new RegExp(pat, 'i'))
    : [];

  for (const term of searchTerms) {
    if (discovered.length >= limit) break;

    const searchUrl = `${HF_API_BASE}?search=${encodeURIComponent(term)}&sort=downloads&direction=-1&limit=${DISCOVERY_SEARCH_LIMIT}&full=true`;
    let repos;
    try {
      repos = await fetchJson(searchUrl);
    } catch (err) {
      console.warn(`[sync] Discovery search skipped for "${term}": ${err.message}`);
      continue;
    }

    if (!Array.isArray(repos)) continue;

    for (const repo of repos) {
      if (discovered.length >= limit) break;
      const repoId = repo?.id;
      if (!repoId || typeof repoId !== 'string') continue;
      if (repo.private || repo.disabled || repo.gated) continue;
      if (seenRepos.has(repoId.toLowerCase())) continue;

      const tags = Array.isArray(repo.tags) ? repo.tags : [];
      if (isBanned([repoId, ...tags])) continue;
      if (excludeRegexes.some((re) => re.test(repoId))) continue;

      const license = extractRepoLicense(repo);
      if (!license || !ALLOWED_LICENSES.has(license)) continue;

      let treeEntries;
      try {
        treeEntries = await fetchJson(`${HF_API_BASE}/${repoId}/tree/main?recursive=true`);
      } catch {
        continue;
      }

      const best = pickBestCandidateFile(treeEntries, {
        format: querySpec.format,
        filePreference: querySpec.file_preference,
        excludeRegexes,
        maxSizeBytes,
      });
      if (!best) continue;

      const downloadUrl = `${HF_RESOLVE_BASE}/${repoId}/resolve/main/${best.path}`;
      if (seenUrls.has(downloadUrl) || seenSha256.has(best.sha256)) continue;

      const repoShort = repoId.split('/').pop() || repoId;
      const candidateId = toSafeModelId(repoShort);
      if (!candidateId || !SAFE_ID_RE.test(candidateId) || seenIds.has(candidateId)) continue;

      const commitSha = typeof repo.sha === 'string' ? repo.sha.slice(0, 12) : 'main';
      const entry = {
        id: candidateId,
        name: repoShort.replace(/[-_]+/g, ' '),
        feature: querySpec.feature,
        version: commitSha,
        format: querySpec.format,
        url: downloadUrl,
        sha256: best.sha256,
        size_bytes: best.sizeBytes,
        license,
        default: false,
        min_ram_mb: Math.min(Number(querySpec.min_ram_mb ?? 4096), maxMinRamMb),
      };

      assertCompliance(entry);
      seenIds.add(entry.id);
      seenUrls.add(entry.url);
      seenRepos.add(repoId.toLowerCase());
      seenSha256.add(entry.sha256);
      discovered.push(entry);
      console.log(
        `[sync] Discovered [${entry.feature}] ${entry.id} from ${repoId} (${entry.license}, ${(entry.size_bytes / 1_048_576).toFixed(2)} MiB, sha256=${entry.sha256.slice(0, 12)}...)`
      );
    }
  }

  return discovered;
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
  const noDiscover = args.has('--no-discover');

  const sourcesConfig = JSON.parse(await readFile(SOURCES_PATH, 'utf8'));
  const seeds = Array.isArray(sourcesConfig.default_seeds) ? sourcesConfig.default_seeds : [];
  const discoveryQueries = Array.isArray(sourcesConfig.discovery_queries)
    ? sourcesConfig.discovery_queries
    : [];
  const maxSizeBytes = Number(sourcesConfig.max_size_bytes ?? DEFAULT_MAX_SIZE_BYTES);
  const featureMaxSizeBytes =
    sourcesConfig.feature_max_size_bytes && typeof sourcesConfig.feature_max_size_bytes === 'object'
      ? sourcesConfig.feature_max_size_bytes
      : {};
  const maxMinRamMb = Number(sourcesConfig.max_min_ram_mb ?? DEFAULT_MAX_MIN_RAM_MB);

  if (seeds.length === 0) {
    throw new Error('scripts/model_sources.json must contain a non-empty default_seeds array');
  }

  for (const seed of seeds) {
    assertCompliance(seed);
  }

  const existing = await readExistingManifest();
  if (offlineValidate) {
    if (!existing) {
      throw new Error(`Manifest not found at ${MANIFEST_PATH}`);
    }
    validateManifest(existing, { maxSizeBytes, featureMaxSizeBytes });
    console.log(
      `[sync] Offline validation PASSED: ${existing.models.length} models, manifest_version=${existing.manifest_version}, updated_at=${existing.updated_at}`
    );
    return;
  }

  const resolvedModels = [];
  const seenIds = new Set();
  const seenUrls = new Set();
  const seenRepos = new Set();
  const seenSha256 = new Set();

  for (const seed of seeds) {
    const entry = await resolveSeedEntry(seed, { streamSha256, maxSizeBytes, featureMaxSizeBytes });
    resolvedModels.push(entry);
    seenIds.add(entry.id);
    seenUrls.add(entry.url);
    seenRepos.add(seed.repo_id.toLowerCase());
    seenSha256.add(entry.sha256);
    console.log(
      `[sync] Verified seed ${entry.id} (${entry.license}, ${(entry.size_bytes / 1_048_576).toFixed(2)} MiB, sha256=${entry.sha256.slice(0, 12)}...)`
    );
  }

  if (!noDiscover) {
    for (const querySpec of discoveryQueries) {
      const extras = await discoverFeatureModels(querySpec, {
        seenIds,
        seenUrls,
        seenRepos,
        seenSha256,
        maxSizeBytes,
        maxMinRamMb,
      });
      resolvedModels.push(...extras);
    }
  }

  // Ensure every feature that has models has at least one default entry without altering pinned defaults.
  const featuresWithDefault = new Set(
    resolvedModels.filter((m) => m.default).map((m) => m.feature)
  );
  for (const model of resolvedModels) {
    if (!featuresWithDefault.has(model.feature)) {
      model.default = true;
      featuresWithDefault.add(model.feature);
    }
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

  validateManifest(nextManifest, { maxSizeBytes, featureMaxSizeBytes });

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
