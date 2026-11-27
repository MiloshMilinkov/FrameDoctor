// FrameDoctor: downloads the pinned PresentMon sidecar into src-tauri/binaries/ and verifies it.
// PresentMon (MIT, Intel) is never committed. Usage:
//   node scripts/fetch-presentmon.mjs            fetch if missing or invalid
//   node scripts/fetch-presentmon.mjs --verify F  check a file against the pinned size and SHA-256
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const SOURCE = "https://github.com/GameTechDev/PresentMon/releases/download/v2.6.0/PresentMon-2.6.0-x64.exe";
const SIZE = 980320;
const SHA256 = "b2a706bc6ad475749e3b7e3409263aa1e6906d45bdcf993f6dbc0f660188f1af";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const target = join(root, "src-tauri", "binaries", "presentmon-x86_64-pc-windows-msvc.exe");

function valid(buf) {
  return buf.length === SIZE && createHash("sha256").update(buf).digest("hex") === SHA256;
}

const verifyAt = process.argv.indexOf("--verify");
if (verifyAt !== -1) {
  const file = process.argv[verifyAt + 1];
  const good = file && existsSync(file) && valid(readFileSync(file));
  console.log(good ? `OK: ${file}` : `FAILED: ${file} does not match PresentMon 2.6.0`);
  process.exit(good ? 0 : 1);
}

if (existsSync(target)) {
  if (valid(readFileSync(target))) {
    console.log("PresentMon 2.6.0 already present and verified.");
    process.exit(0);
  }
  rmSync(target);
  console.warn("Existing PresentMon failed verification; downloading again.");
}

const res = await fetch(SOURCE);
if (!res.ok) {
  console.error(`Download failed: HTTP ${res.status} from ${SOURCE}`);
  process.exit(1);
}
const buf = Buffer.from(await res.arrayBuffer());
if (!valid(buf)) {
  console.error("Downloaded file does not match the pinned size and SHA-256; nothing was written.");
  process.exit(1);
}
mkdirSync(dirname(target), { recursive: true });
writeFileSync(`${target}.tmp`, buf);
renameSync(`${target}.tmp`, target);
console.log(`PresentMon 2.6.0 verified and saved to ${target}`);
