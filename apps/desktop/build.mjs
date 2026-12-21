import { createHash } from "node:crypto";
import { copyFile, mkdir, readFile, readdir, writeFile } from "node:fs/promises";
import { build } from "esbuild";
import { Scanner } from "@tailwindcss/oxide";
import { compile } from "tailwindcss";

const icons = JSON.parse(await readFile("src-tauri/icons/hashes.json", "utf8"));
for (const file of ["icon.svg", ...["png", "ico", "icns"].map((ext) => `src-tauri/icons/icon.${ext}`)]) {
  if (createHash("sha256").update(await readFile(file)).digest("hex") !== icons[file]) {
    throw new Error(`图标 ${file} 与印章清单不一致，请核对 icon.svg 后执行 npm run icons`);
  }
}

const lock = JSON.parse(await readFile("package-lock.json", "utf8"));
const allowed = new Set(["MIT", "Apache-2.0", "Apache-2.0 OR MIT", "0BSD"]);
for (const [name, pkg] of Object.entries(lock.packages)) {
  if (!allowed.has(pkg.license)) {
    throw new Error(`请核对前端依赖许可证 ${name} (${pkg.license})`);
  }
}

// 只嵌入本地资源。界面只调用应用自身命令，不开放任何插件权限，CSP 禁止外网。
const config = JSON.parse(await readFile("src-tauri/tauri.conf.json", "utf8"));
const { security } = config.app;
const directives = security.csp.split(";").map((entry) => entry.trim());
const local = new Set(["script-src", "style-src", "img-src"]);
for (const entry of directives) {
  const [name, source, ...extra] = entry.split(/\s+/);
  if (source !== (local.has(name) ? "'self'" : "'none'") || extra.length) {
    throw new Error(`CSP 超出离线范围 ${entry}`);
  }
}
if (!directives.includes("default-src 'none'") || !directives.includes("connect-src 'none'")
    || config.build.devUrl || security.devCsp || security.capabilities.length) {
  throw new Error("只允许内嵌页面，禁止网络连接与额外权限");
}
const html = await readFile("index.html", "utf8");
for (const [, url] of html.matchAll(/(?:src|href)\s*=\s*([^\s>]+)/gi)) {
  if (url === '"/main.js"' || url === '"/style.css"') continue;
  throw new Error("HTML 只允许引用本地脚本和样式");
}

await mkdir("dist", { recursive: true });
const outputs = new Set(["index.html", "style.css", "main.js"]);
for (const file of await readdir("dist")) {
  if (!outputs.has(file)) throw new Error(`dist 含未声明的打包文件 ${file}`);
}
await copyFile("index.html", "dist/index.html");
const tailwind = await readFile(new URL(import.meta.resolve("tailwindcss/index.css")), "utf8");
const css = await compile(`${tailwind}\n${await readFile("src/app.css", "utf8")}`);
const scanner = new Scanner({
  sources: [
    { base: process.cwd(), pattern: "src/**/*.tsx", negated: false },
    { base: process.cwd(), pattern: "src/**/*.ts", negated: false },
  ],
});
await writeFile("dist/style.css", css.build(scanner.scan()));
await build({
  entryPoints: ["src/main.tsx"],
  bundle: true,
  minify: true,
  format: "esm",
  target: "es2022",
  outfile: "dist/main.js",
});
