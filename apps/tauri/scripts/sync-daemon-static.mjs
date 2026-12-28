import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);

const distDir = path.resolve(__dirname, "../dist");
const targetDir = path.resolve(__dirname, "../../../crates/mesh-daemon/static");

const distIndex = path.join(distDir, "index.html");
const distAssets = path.join(distDir, "assets");

if (!fs.existsSync(distIndex) || !fs.existsSync(distAssets)) {
  console.error(
    `[sync-daemon-static] Missing frontend build outputs in ${distDir}. Expected index.html and assets/. Run vite build first.`
  );
  process.exit(1);
}

fs.mkdirSync(targetDir, { recursive: true });

// Remove stale files from previous builds while preserving .gitkeep and file-viewer
for (const entry of fs.readdirSync(targetDir, { withFileTypes: true })) {
  if (entry.name === ".gitkeep" || entry.name === "file-viewer") {
    continue;
  }
  fs.rmSync(path.join(targetDir, entry.name), { recursive: true, force: true });
}

let copiedCount = 0;
for (const entry of fs.readdirSync(distDir, { withFileTypes: true })) {
  if (entry.name === "file-viewer") {
    continue;
  }
  const srcPath = path.join(distDir, entry.name);
  const dstPath = path.join(targetDir, entry.name);
  fs.cpSync(srcPath, dstPath, { recursive: true, force: true });
  copiedCount += 1;
}

const targetIndex = path.join(targetDir, "index.html");
const targetAssets = path.join(targetDir, "assets");

if (!fs.existsSync(targetIndex) || !fs.existsSync(targetAssets)) {
  console.error(
    `[sync-daemon-static] Sync verification failed: index.html or assets/ missing in ${targetDir}.`
  );
  process.exit(1);
}

const jsAssets = fs
  .readdirSync(targetAssets)
  .filter((name) => name.endsWith(".js"));

if (jsAssets.length === 0) {
  console.error(
    `[sync-daemon-static] Sync verification failed: no .js files found in ${targetAssets}.`
  );
  process.exit(1);
}

console.log(
  `[sync-daemon-static] Synced ${copiedCount} entries (${jsAssets.length} JS assets) from ${distDir} to ${targetDir}`
);
