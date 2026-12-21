// 与顶栏同一枚宋体「素」字章。用本机字体先栅格化，再由锁定版本的 Tauri 生成平台资源。
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFile, mkdir, readFile, writeFile } from "node:fs/promises";
import { startHarness } from "./cdp.mjs";

const out = "../../target/desktop-icons";
await mkdir(out, { recursive: true });
const svg = await readFile("icon.svg", "utf8");
const { cdp, js, close } = await startHarness();
try {
  await cdp("Emulation.setDeviceMetricsOverride", { width: 1024, height: 1024, deviceScaleFactor: 1, mobile: false });
  await cdp("Emulation.setDefaultBackgroundColorOverride", { color: { r: 0, g: 0, b: 0, a: 0 } });
  await js(`document.body.style.margin = "0"; document.body.innerHTML = ${JSON.stringify(svg)}; document.fonts.ready.then(() => true)`);
  const { data } = await cdp("Page.captureScreenshot", { format: "png" });
  await writeFile(`${out}/seal.png`, Buffer.from(data, "base64"));
} finally {
  await close();
}

execFileSync(process.execPath, ["node_modules/@tauri-apps/cli/tauri.js", "icon", `${out}/seal.png`, "-o", out]);
const files = ["icon.svg"];
for (const file of ["icon.png", "icon.ico", "icon.icns"]) {
  const dest = `src-tauri/icons/${file}`;
  await copyFile(`${out}/${file}`, dest);
  files.push(dest);
}
const sums = {};
for (const file of files) sums[file] = createHash("sha256").update(await readFile(file)).digest("hex");
await writeFile("src-tauri/icons/hashes.json", JSON.stringify(sums, null, 2) + "\n");
