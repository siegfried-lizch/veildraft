// 打包浏览器冒烟预览到 target/ui-preview（不进入 dist，不随安装包分发）。
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { build } from "esbuild";
import { Scanner } from "@tailwindcss/oxide";
import { compile } from "tailwindcss";

const out = new URL("../../../target/ui-preview/", import.meta.url);
await mkdir(out, { recursive: true });
const tailwind = await readFile(new URL(import.meta.resolve("tailwindcss/index.css")), "utf8");
const css = await compile(`${tailwind}\n${await readFile("src/app.css", "utf8")}`);
const scanner = new Scanner({
  sources: [
    { base: process.cwd(), pattern: "src/**/*.tsx", negated: false },
    { base: process.cwd(), pattern: "src/**/*.ts", negated: false },
  ],
});
await writeFile(new URL("style.css", out), css.build(scanner.scan()));
const html = (await readFile("index.html", "utf8")).replace('"/style.css"', '"./style.css"').replace('"/main.js"', '"./main.js"');
await writeFile(new URL("index.html", out), html);
await build({ entryPoints: ["src/dev/preview.tsx"], bundle: true, format: "esm", target: "es2022", outfile: new URL("main.js", out).pathname });
console.log(new URL(".", out).pathname);
