import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { Readable } from "node:stream";
import { pipeline } from "node:stream/promises";
import { fileURLToPath } from "node:url";

const HOST_TRIPLE = "x86_64-pc-windows-msvc";
const DEFAULT_CUDA_PATH = "C:\\Program Files\\NVIDIA GPU Computing Toolkit\\CUDA\\v12.9";

const CUDA_DLLS = [
  "cudart64_12.dll",
  "cublas64_12.dll",
  "cublasLt64_12.dll",
];

const MSVC_RUNTIME_DLLS = [
  "msvcp140.dll",
  "vcruntime140.dll",
  "vcruntime140_1.dll",
];

// Whisper model shipped inside the installer, so the first dictation works offline.
const BUNDLED_MODEL = {
  file: "ggml-small.bin",
  url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small.bin",
  sha256: "1be3a9b2063867b937e64e2ec7483364a79917e157fa98c5d94b5c1fffea987b",
};

const scriptDir = path.dirname(fileURLToPath(import.meta.url));
const desktopDir = path.resolve(scriptDir, "..");

function buildSidecar(label, targetDir, extraArgs = [], extraEnv = {}) {
  console.log(`[stage-sidecar] Building wk-inference (${label}) in release mode...`);
  const result = spawnSync(
    "cargo",
    ["build", "--release", "-p", "wk-inference", "--target-dir", targetDir, ...extraArgs],
    {
      cwd: desktopDir,
      env: { ...process.env, ...extraEnv },
      stdio: "inherit",
      shell: false,
    },
  );

  if (result.error) {
    console.error(`[stage-sidecar] Failed to launch cargo: ${result.error.message}`);
    process.exit(1);
  }
  if (result.status !== 0) {
    console.error(`[stage-sidecar] cargo build exited with status ${result.status ?? 1}`);
    process.exit(result.status ?? 1);
  }
}

function statRequiredFile(label, filePath) {
  let stats;
  try {
    stats = fs.statSync(filePath);
  } catch (err) {
    if (err && err.code === "ENOENT") {
      console.error(`[stage-sidecar] Missing required file (${label}): ${filePath}`);
      process.exit(1);
    }
    throw err;
  }

  if (!stats.isFile()) {
    console.error(`[stage-sidecar] Missing required file (${label}): ${filePath} (not a regular file)`);
    process.exit(1);
  }

  return stats;
}

function stageFile({ label, src, dest, srcStat }) {
  fs.mkdirSync(path.dirname(dest), { recursive: true });
  const relDest = path.relative(desktopDir, dest);

  if (fs.existsSync(dest)) {
    const dstStat = fs.statSync(dest);
    if (
      dstStat.isFile() &&
      srcStat.size === dstStat.size &&
      Math.trunc(srcStat.mtimeMs) === Math.trunc(dstStat.mtimeMs)
    ) {
      console.log(`[stage-sidecar] up-to-date: ${relDest} (${srcStat.size} bytes)`);
      return;
    }
  }

  fs.copyFileSync(src, dest);
  fs.utimesSync(dest, srcStat.atime, srcStat.mtime);
  console.log(`[stage-sidecar] copied: ${src} -> ${relDest} (${srcStat.size} bytes)`);
}

async function sha256(filePath) {
  const hash = createHash("sha256");
  await pipeline(fs.createReadStream(filePath), hash);
  return hash.digest("hex");
}

/** Stages the bundled model from the local model folder, or downloads it; the hash is always checked. */
async function stageModel(dest) {
  if (fs.existsSync(dest) && (await sha256(dest)) === BUNDLED_MODEL.sha256) {
    console.log(`[stage-sidecar] up-to-date: ${path.relative(desktopDir, dest)}`);
    return;
  }

  fs.mkdirSync(path.dirname(dest), { recursive: true });
  const partial = `${dest}.part`;
  const local = path.join(os.homedir(), ".whisperkey", "models", BUNDLED_MODEL.file);
  if (fs.existsSync(local) && (await sha256(local)) === BUNDLED_MODEL.sha256) {
    fs.copyFileSync(local, partial);
  } else {
    console.log(`[stage-sidecar] Downloading ${BUNDLED_MODEL.url}`);
    const response = await fetch(BUNDLED_MODEL.url);
    if (!response.ok || !response.body) {
      throw new Error(`model download failed with HTTP ${response.status}`);
    }
    await pipeline(Readable.fromWeb(response.body), fs.createWriteStream(partial));
  }

  const actual = await sha256(partial);
  if (actual !== BUNDLED_MODEL.sha256) {
    fs.rmSync(partial);
    throw new Error(`model hash mismatch: expected ${BUNDLED_MODEL.sha256}, got ${actual}`);
  }
  fs.renameSync(partial, dest);
  console.log(`[stage-sidecar] staged model: ${path.relative(desktopDir, dest)}`);
}

async function main() {
  const cargoTargetDir = process.env.CARGO_TARGET_DIR
    ? path.resolve(desktopDir, process.env.CARGO_TARGET_DIR)
    : path.join(desktopDir, "target");
  // Separate target folder: both variants produce the same file name.
  const cpuTargetDir = path.join(cargoTargetDir, "cpu");

  buildSidecar("CUDA", cargoTargetDir);
  // llamafile kernels speed up the f16 matrix products that dominate CPU inference.
  buildSidecar("CPU", cpuTargetDir, ["--no-default-features"], { GGML_LLAMAFILE: "ON" });

  const cudaRoot = process.env.CUDA_PATH || process.env.CUDA_PATH_V12_9 || DEFAULT_CUDA_PATH;
  const cudaBinDir = path.join(cudaRoot, "bin");
  const windowsRoot = process.env.SystemRoot || process.env.WINDIR || "C:\\Windows";
  const system32Dir = path.join(windowsRoot, "System32");

  const binariesDir = path.join(desktopDir, "src-tauri", "binaries");
  const runtimeDir = path.join(binariesDir, "runtime");

  const entries = [
    {
      label: "wk-inference sidecar",
      src: path.join(cargoTargetDir, "release", "wk-inference.exe"),
      dest: path.join(binariesDir, `wk-inference-${HOST_TRIPLE}.exe`),
    },
    {
      label: "wk-inference CPU sidecar",
      src: path.join(cpuTargetDir, "release", "wk-inference.exe"),
      dest: path.join(binariesDir, `wk-inference-cpu-${HOST_TRIPLE}.exe`),
    },
    ...CUDA_DLLS.map((dll) => ({
      label: `CUDA runtime DLL (${dll})`,
      src: path.join(cudaBinDir, dll),
      dest: path.join(runtimeDir, dll),
    })),
    ...MSVC_RUNTIME_DLLS.map((dll) => ({
      label: `MSVC runtime DLL (${dll})`,
      src: path.join(system32Dir, dll),
      dest: path.join(runtimeDir, dll),
    })),
  ];

  // Validate all inputs before copying large DLLs (e.g. cublasLt64_12.dll).
  const validated = entries.map((entry) => ({
    ...entry,
    srcStat: statRequiredFile(entry.label, entry.src),
  }));

  for (const entry of validated) {
    stageFile(entry);
  }

  await stageModel(path.join(binariesDir, "models", BUNDLED_MODEL.file));
}

main().catch((err) => {
  console.error(`[stage-sidecar] ${err.message}`);
  process.exit(1);
});
