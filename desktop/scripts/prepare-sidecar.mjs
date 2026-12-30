// Builds island-cli in release mode and stages it as a bundled resource so the
// installer ships it next to the main executable. Run automatically before
// `tauri build` (see tauri.conf.json beforeBuildCommand).
import { execSync } from "node:child_process";
import { copyFileSync, mkdirSync, existsSync, statSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const ext = process.platform === "win32" ? ".exe" : "";

const destDir = join(root, "src-tauri", "binaries");
const dest = join(destDir, `island-cli${ext}`);
if (process.env.SKIP_SIDECAR_BUILD === "1" && statSync(dest, { throwIfNoEntry: false })?.isFile()) {
  console.log(`[sidecar] skipping build, using cached ${dest}`);
  process.exit(0);
}

console.log("[sidecar] building island-cli (release)…");
execSync("cargo build -p island-cli --release", { cwd: root, stdio: "inherit" });

const built = join(root, "target", "release", `island-cli${ext}`);
if (!existsSync(built)) {
  throw new Error(`island-cli build output not found at ${built}`);
}

mkdirSync(destDir, { recursive: true });
copyFileSync(built, dest);
console.log(`[sidecar] staged ${dest}`);
