// 无头 Chrome 驱动层（截图门禁与界面流程冒烟共用）：本地 127.0.0.1 静态服务 + CDP。
// 只加载 target/ui-preview 下的模拟后端预览包，不访问任何外部网络。
import { spawn } from "node:child_process";
import { existsSync } from "node:fs";
import { readFile, rm } from "node:fs/promises";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { extname, join } from "node:path";
import { fileURLToPath } from "node:url";

export const ROOT = fileURLToPath(new URL("../../../target/ui-preview/", import.meta.url));
const DESKTOP = ["/Applications/Google Chrome.app/Contents/MacOS/Google Chrome", "C:/Program Files/Google/Chrome/Application/chrome.exe", "/usr/bin/google-chrome", "/usr/bin/chromium"];
export const CHROME = process.env.CHROME ?? DESKTOP.find((p) => existsSync(p));
export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

export async function startHarness() {
  if (!CHROME) throw new Error("未找到 Chrome，请用环境变量 CHROME 指定浏览器路径");
  if (!existsSync(join(ROOT, "index.html"))) throw new Error("请先运行 npm run preview 生成预览包");
  // ---------- 本地静态服务（仅 127.0.0.1） ----------
  const TYPES = { ".html": "text/html; charset=utf-8", ".js": "text/javascript", ".css": "text/css" };
  const server = createServer(async (req, res) => {
    const path = new URL(req.url, "http://x").pathname;
    try {
      const body = await readFile(join(ROOT, path === "/" ? "index.html" : path.slice(1)));
      res.writeHead(200, { "content-type": TYPES[extname(path)] ?? "text/html; charset=utf-8" });
      res.end(body);
    } catch {
      res.writeHead(404).end();
    }
  });
  await new Promise((r) => server.listen(0, "127.0.0.1", r));
  const BASE = `http://127.0.0.1:${server.address().port}/`;

  // ---------- 无头 Chrome + CDP ----------
  const profile = join(tmpdir(), `veildraft-gate-${process.pid}`);
  const chrome = spawn(CHROME, ["--headless=new", "--disable-background-networking", "--disable-component-update", "--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE localhost, EXCLUDE 127.0.0.1", "--remote-debugging-port=0", `--user-data-dir=${profile}`, "--no-first-run", "--no-default-browser-check", "--hide-scrollbars=false", "--lang=zh-CN", "about:blank"], { stdio: ["ignore", "ignore", "pipe"] });
  const wsUrl = await new Promise((resolve, reject) => {
    let buf = "";
    chrome.stderr.on("data", (d) => {
      buf += d;
      const m = buf.match(/DevTools listening on (ws:\/\/\S+)/);
      if (m) resolve(m[1]);
    });
    setTimeout(() => reject(new Error("Chrome 启动超时")), 15000);
  });
  const port = new URL(wsUrl).port;
  const page = (await (await fetch(`http://127.0.0.1:${port}/json/list`)).json()).find((t) => t.type === "page");
  const ws = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((r) => ws.addEventListener("open", r, { once: true }));
  let seq = 0;
  const pending = new Map();
  const errors = [];
  ws.addEventListener("message", (ev) => {
    const m = JSON.parse(ev.data);
    if (m.id && pending.has(m.id)) {
      pending.get(m.id)(m);
      pending.delete(m.id);
    }
    if (m.method === "Runtime.exceptionThrown") errors.push(m.params.exceptionDetails.exception?.description ?? m.params.exceptionDetails.text);
    if (m.method === "Runtime.consoleAPICalled" && m.params.type === "error") errors.push(m.params.args.map((a) => a.value ?? a.description).join(" "));
  });
  const cdp = (method, params = {}) =>
    new Promise((res, rej) => {
      const id = ++seq;
      pending.set(id, (m) => (m.error ? rej(new Error(`${method}: ${m.error.message}`)) : res(m.result)));
      ws.send(JSON.stringify({ id, method, params }));
    });
  const js = async (expr) => {
    const r = await cdp("Runtime.evaluate", { expression: expr, awaitPromise: true, returnByValue: true });
    if (r.exceptionDetails) throw new Error(`${expr}\n${r.exceptionDetails.exception?.description ?? r.exceptionDetails.text}`);
    return r.result.value;
  };
  async function waitFor(expr, what, timeout = 10000) {
    const t0 = Date.now();
    while (Date.now() - t0 < timeout) {
      if (await js(expr).catch(() => false)) return;
      await sleep(80);
    }
    throw new Error(`等待超时：${what}`);
  }
  const text = (s) => `document.body.innerText.includes(${JSON.stringify(s)})`;
  const click = (sel) => js(`(() => { const e = document.querySelector(${JSON.stringify(sel)}); if (!e) return false; e.click(); return true; })()`);
  const clickText = (t, sel = "button") => js(`(() => { const e = [...document.querySelectorAll(${JSON.stringify(sel)})].find(x => x.textContent.trim() === ${JSON.stringify(t)}); if (!e) return false; e.click(); return true; })()`);
  const drop = (paths) => js(`(async () => { for (let i = 0; i < 100 && !window.__mockDrop; i++) await new Promise(r => setTimeout(r, 50)); window.__mockDrop(${JSON.stringify(paths)}); return true; })()`);

  await cdp("Page.enable");
  await cdp("Runtime.enable");
  async function open(query) {
    await cdp("Page.navigate", { url: `${BASE}?${query}` });
    await waitFor(`document.readyState === 'complete' && !!document.querySelector('header[data-gate="header"]')`, "顶栏出现");
  }

  async function close() {
    await cdp("Emulation.clearDeviceMetricsOverride").catch(() => undefined);
    ws.close();
    chrome.kill();
    server.close();
    await rm(profile, { recursive: true, force: true }).catch(() => undefined);
  }
  return { cdp, js, waitFor, text, click, clickText, drop, open, close, errors, BASE };
}
