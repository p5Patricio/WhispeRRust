import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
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

const scriptDir = path.dirname(fileURLToPath(import.meta.url));
const desktopDir = path.resolve(scriptDir, "..");

function buildSidecar() {
  console.log("[stage-sidecar] Building wk-inference in release mode...");
  const result = spawnSync("cargo", ["build", "--release", "-p", "wk-inference"], {
    cwd: desktopDir,
    stdio: "inherit",
    shell: false,
  });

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

function main() {
  buildSidecar();

  const cargoTargetDir = process.env.CARGO_TARGET_DIR
    ? path.resolve(desktopDir, process.env.CARGO_TARGET_DIR)
    : path.join(desktopDir, "target");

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
}

main();
