// 界面核心交互冒烟（模拟后端 + 无头 Chrome）：极速 ≤ 2 步导出与还原、取消勾选零复活、自动判流各分支、
// 粘贴文字、转为新项目必经恢复码、公用电脑内存模式关闭拦截、浏览器痕迹拦截与全局快捷键。
// 还原疑似项人工确认、项目粘贴文字摘要、查看全文补漏、词表批量导入与极速并入已有项目。
// 地区名独立分组、分组头全选替换 / 取消全选、设置「默认替换地区名」、全文划词补录地区与机构内残留拦截说明。
// 双模式摘要由 MaskPlan 驱动——勾选、改词、补录、合并都发 mask_plan_update，导出只带 planVersion；
// 复查新词退回摘要、已登记残留按代号聚合并累积放行、短简称须明确「确认替换 / 不替换」。
// 用法：npm run preview && node scripts/ui-flows.mjs
import { readFileSync } from "node:fs";
import { sleep, startHarness } from "./cdp.mjs";

const { version } = JSON.parse(readFileSync(new URL("../package.json", import.meta.url), "utf8"));
const h = await startHarness();
const { cdp, js, waitFor, text, clickText, drop, open, close, errors } = h;
await cdp("Emulation.setDeviceMetricsOverride", { width: 1100, height: 720, deviceScaleFactor: 1, mobile: false });

const results = [];
async function flow(name, run) {
  // ONLY=关键字 只跑名称匹配的流程。
  if (process.env.ONLY && !name.includes(process.env.ONLY)) return;
  try {
    await run();
    results.push([name, true]);
    console.log(`✓ ${name}`);
  } catch (e) {
    results.push([name, false, e.message]);
    console.log(`✗ ${name}\n    ${e.message.split("\n")[0]}`);
    if (process.env.SHOT) {
      const { data } = await cdp("Page.captureScreenshot", { format: "png" });
      (await import("node:fs")).writeFileSync(`${process.env.SHOT}/${results.length}.png`, Buffer.from(data, "base64"));
    }
  }
}
const assert = (ok, msg) => {
  if (!ok) throw new Error(msg);
};
const calls = (cmd) => js(`window.__mockCalls.filter(c => c.cmd === ${JSON.stringify(cmd)}).map(c => c.request)`);
const key = (k, mods = 0, code = k, vk = 0) => cdp("Input.dispatchKeyEvent", { type: "keyDown", key: k, code, modifiers: mods, windowsVirtualKeyCode: vk }).then(() => cdp("Input.dispatchKeyEvent", { type: "keyUp", key: k, code, modifiers: mods, windowsVirtualKeyCode: vk }));
const CTRL = process.platform === "darwin" ? 4 : 2;
const dialogs = () => js(`document.querySelectorAll('[role="dialog"]').length`);
const setInput = (sel, v) =>
  js(`(() => { const el = document.querySelector(${JSON.stringify(sel)}); const proto = el instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype; Object.getOwnPropertyDescriptor(proto, 'value').set.call(el, ${JSON.stringify(v)}); el.dispatchEvent(new Event('input', { bubbles: true })); return true; })()`);
const ROWS = `[...document.querySelectorAll('[id="main"] > div:not([hidden]) section[aria-label="脱敏摘要"] [data-row]')]`;
const rowOf = (original) => `${ROWS}.find(r => r.getAttribute('aria-label').startsWith(${JSON.stringify(original + "，")}))`;
const rowCheckbox = (original) => `${rowOf(original)}?.querySelector('input')`;
const planEdits = async (session) => (await calls("mask_plan_update")).filter((r) => !session || r.scanSessionId === session);
const planVersion = (session) => js(`window.__mockPlans.get(${JSON.stringify(session)}).version`);
/** 本批两字以内短简称：点行内「确认替换」或「不替换」。 */
async function decide(word, replace) {
  await js(`[...${rowOf(word)}.querySelectorAll('button')].find(b => b.textContent === ${JSON.stringify(replace ? "确认替换" : "不替换")}).click()`);
  await waitFor(`![...(${rowOf(word)}?.querySelectorAll('button') ?? [])].some(b => b.textContent === '不替换')`, `短简称“${word}”已处理`);
  await settled();
}
/** 项目首次导出会撞上同名文件（模拟后端），按报错条的唯一出路「换文件夹」后重导。 */
async function projectExport() {
  await settled();
  await clickText("一键导出");
  await waitFor(`!!document.querySelector('[data-error-action="pickDir"]') || document.body.innerText.includes('已导出')`, "导出或同名拦截");
  if (await js(`!!document.querySelector('[data-error-action="pickDir"]')`)) {
    assert(await js(text("目标位置已有同名文件")), "应原样显示后端标题");
    await clickText("换文件夹");
    await waitFor(`!document.querySelector('[data-error-action]')`, "已换文件夹");
    await clickText("一键导出");
  }
  await waitFor(text("已导出 1 份"), "项目导出完成");
}
/** 等计划编辑落定（摘要与底栏不再忙）。 */
/** 短简称只在摘要顶部待办条点名并锁住导出；底栏风险条不再提短简称，主按钮悬停说明原因。 */
const SHORT_BAR = `document.querySelector('[id="main"] > div:not([hidden]) [data-short-bar]')`;
const FOOT = `[...document.querySelectorAll('footer[data-gate="actionbar"]')].find(f => f.offsetParent)`;
const shortLocked = (word) =>
  `(() => { const bar = ${SHORT_BAR}; const foot = ${FOOT}; const btn = foot && [...foot.querySelectorAll('button')].find(b => /一键导出|脱敏并复制/.test(b.innerText));
    return !!bar && bar.innerText.includes('“${word}”') && !!btn && btn.disabled && foot.querySelector('[data-primary-hint]')?.title === '请先处理顶部待确认短简称' && !foot.innerText.includes('短简称'); })()`;
const settled = () => sleep(30).then(() => waitFor(`!window.__planBusy`, "计划编辑落定")).then(() => sleep(60));

await flow("引擎退回规则模式时，极速与项目均常驻人名漏识提醒", async () => {
  await open("");
  const warning = text("纯规则：人名容易漏识，请核对或划词补录");
  await waitFor(warning, "极速模式提醒");
  await key("2", CTRL, "Digit2", 50);
  await waitFor(`document.querySelector('header [role="tab"][aria-selected="true"]').textContent.includes('项目')`, "项目模式");
  assert(await js(warning), "项目模式缺少规则提醒");
});

for (const project of [false, true]) {
  await flow(`${project ? "项目" : "极速"}取消识别后忽略晚到结果和错误`, async () => {
    if (project) await unlockProject();
    else await open("");
    const cmd = project ? "doc_inspect_files" : "quick_inspect_input";
    // 由测试控制响应时序，第二次取消后才放行第一次的结果。
    await js(`(() => {
      const api = window.__TAURI_INTERNALS__, invoke = api.invoke;
      window.pending = [];
      api.invoke = (name, args) => name !== "${cmd}" ? invoke(name, args)
        : new Promise((resolve, reject) => pending.push((fail) => fail ? reject(new Error("late")) : invoke(name, args).then(resolve, reject)));
    })()`);
    for (let i = 0; i < 2; i++) {
      await drop(["/Users/demo/Desktop/合成股权转让协议.docx"]);
      await waitFor(text("取消识别"), "出现取消按钮");
      await clickText("取消识别");
      await waitFor(`!(${text("取消识别")})`, "取消立即退出进度", 1500);
    }
    await js("pending[0]()");
    await sleep(100);
    assert(!(await js(`!!document.querySelector('section[aria-label="脱敏摘要"]')`)), "第一次取消的结果覆盖了首页");
    await drop(["/Users/demo/Desktop/合成估值表.xlsx"]);
    await waitFor(text("取消识别"), "新任务运行中");
    await js("pending[1](true)");
    await sleep(100);
    assert(await js(text("取消识别")), "晚到错误打断了新任务");
    await js("pending[2]()");
    await waitFor(`!!document.querySelector('section[aria-label="脱敏摘要"]')`, "新任务正常出结果");
  });
}

await flow("极速脱敏：拖入 → 一键导出（零弹窗），每次勾选都落成计划编辑，导出只带 planVersion", async () => {
  await open("");
  await drop(["/Users/demo/Desktop/合成股权转让协议.docx", "/Users/demo/Desktop/合成估值表.xlsx"]);
  await waitFor(`!!document.querySelector('section[aria-label="脱敏摘要"] [data-row]')`, "摘要");
  assert((await dialogs()) === 0, "摘要出现时不应弹窗");
  assert(await js(shortLocked("星屿")), "短简称未确认时应在顶部点名并锁住导出");
  await decide("星屿", false);
  await js(`${rowCheckbox("云杉零号合成科技有限公司")}.click()`);
  await js(`${rowCheckbox("合成市金融监管局")}.click()`);
  await clickText("展开", '[role="group"][aria-label="低置信"] button[data-group-toggle]');
  await js(`${rowCheckbox("零号")}.click()`);
  await waitFor(`${rowCheckbox("零号")}?.checked && ${rowCheckbox("合成市金融监管局")}.checked && !${rowCheckbox("云杉零号合成科技有限公司")}.checked`, "勾选落定");
  await settled();
  const edits = (await planEdits()).map((r) => `${r.action}:${r.original}:${r.selected}`);
  assert(JSON.stringify(edits) === JSON.stringify(["toggle:星屿:false", "toggle:云杉零号合成科技有限公司:false", "toggle:合成市金融监管局:true", "toggle:零号:true"]), `计划编辑不对：${edits}`);
  const versions = (await planEdits()).map((r) => r.planVersion);
  assert(JSON.stringify(versions) === "[1,2,3,4]", `编辑必须串行递增版本：${versions}`);
  await settled();
  await clickText("一键导出");
  await waitFor(text("已导出 2 份"), "导出完成");
  const [req] = (await calls("quick_export_masked")).slice(-1);
  assert(req.planVersion === (await planVersion(req.quickSessionId)) && req.planVersion === 5, `导出应带最新计划版本：${req.planVersion}`);
  assert(!req.excludedOriginals.length && !req.includedPublicOriginals.length && req.includedLowConfidenceOriginals === undefined && req.extraManualTerms === undefined, "旧放行数组必须置空");
  assert(req.amountMode === "Mask", "极速模式金额默认必须是遮罩");
  assert(await js(text("登记词已复查")), "缺少登记词复查提示");
});

await flow("Ctrl+Enter 触发一键导出", async () => {
  await open("");
  await drop(["/Users/demo/Desktop/合成股权转让协议.docx"]);
  await waitFor(`!!document.querySelector('section[aria-label="脱敏摘要"] [data-row]')`, "摘要");
  await decide("星屿", true);
  await settled();
  await key("Enter", CTRL, "Enter", 13);
  await waitFor(text("已导出 1 份"), "导出完成");
  assert((await planEdits()).some((r) => r.action === "toggle" && r.original === "星屿" && r.selected === true), "确认替换应落成计划勾选");
});

await flow("极速还原：拖回 → 一键还原导出（2 步）", async () => {
  await open("");
  await drop(["/Users/demo/Desktop/合成股权转让协议_脱敏_K7Q2.docx"]);
  await waitFor(text("已匹配"), "还原摘要");
  assert((await dialogs()) === 0, "唯一高吻合不应弹窗");
  await clickText("一键还原");
  await waitFor(text("已还原并保存，另有 5 处疑似项建议人工核对"), "还原完成");
  const [req] = (await calls("quick_save_restored")).slice(-1);
  assert(JSON.stringify(req.confirmedSuspectIds) === "[]", "未勾选时不得提交任何人工确认项");
});

await flow("只拖入 PDF：行内拦截并一键切到项目模式", async () => {
  await open("");
  await drop(["/Users/demo/Desktop/合成年报.pdf"]);
  await waitFor(text("极速模式不支持 PDF"), "PDF 拦截");
  await clickText("去项目模式");
  await waitFor(`document.querySelector('header [role="tab"][aria-selected="true"]').textContent.includes('项目')`, "切到项目模式");
});

await flow("混合原件与回传件：选择方向后只还原", async () => {
  await open("");
  await drop(["/Users/demo/Desktop/合成股权转让协议.docx", "/Users/demo/Desktop/合成股权转让协议_脱敏_K7Q2.docx"]);
  await waitFor(text("同时有原件和回传件"), "混合提示");
  await clickText("还原回传件");
  await waitFor(text("已匹配"), "还原摘要");
  const [req] = (await calls("quick_inspect_input")).slice(-1);
  assert(req.forceFlow === "Restore" && req.source.paths.length === 1, "二次调用应携带 forceFlow 与回传件路径");
});

await flow("多批次接近：弹窗选择后还原", async () => {
  await open("");
  await drop(["/Users/demo/Desktop/多批_脱敏_改稿.docx"]);
  await waitFor(text("请选择这份文件对应的外发记录"), "选批弹窗");
  await clickText("还原", '[role="dialog"] button');
  await waitFor(text("已匹配"), "还原摘要");
});

await flow("无匹配记录：引导去项目模式或导入还原钥匙", async () => {
  await open("");
  await drop(["/Users/demo/Desktop/无记录_脱敏_改稿.docx"]);
  await waitFor(text("没找到对应的外发记录"), "无匹配");
  assert(await js(text("导入钥匙")) && await js(text("去项目还原")), "缺少导入钥匙或项目还原入口");
});

await flow("Ctrl+V 粘贴文字 → 脱敏并复制", async () => {
  await open("");
  await js(`window.__mock.clipboard = window.__mockSample`);
  await sleep(300);
  await key("v", CTRL, "KeyV", 86);
  await waitFor(text("脱敏并复制"), "文字摘要");
  await decide("星屿", true);
  await settled();
  await clickText("脱敏并复制");
  await waitFor(text("已脱敏并复制"), "复制完成");
  assert(await js(`window.__mock.clipboard.includes('[公司A]') || window.__mock.clipboard.includes('[金额1]')`), "剪贴板应为脱敏文字");
});

for (const restore of [false, true]) {
  const action = restore ? "还原" : "脱敏";
  await flow(action + "后剪贴板占用：保留结果、禁止误报、可直接重试", async () => {
    await open("");
    await js(`window.__mock.clipboard = ${restore ? "'[公司A]签署合同'" : "window.__mockSample"}`);
    await key("v", CTRL, "KeyV", 86);
    const label = action + "并复制";
    await waitFor(text(label), "文字摘要");
    if (!restore) await decide("星屿", true);
    await js(`Object.defineProperty(window.__mock, "clipboard", { writable: false }) && true`);
    await clickText(label);
    await waitFor(text("继续处理"), "文字结果");
    assert(!(await js(text(restore ? "已还原并复制" : "已脱敏并复制"))), "复制失败仍显示成功，剪贴板可能保留原文");
    assert(await js(text("复制失败，请勿粘贴")), "缺少常驻警告");
    await js(`Object.defineProperty(window.__mock, "clipboard", { writable: true }) && true`);
    await clickText("重试复制");
    await waitFor(text(restore ? "已还原并复制" : "已脱敏并复制"), "重试复制完成");
    assert((await calls(restore ? "quick_save_restored" : "quick_export_masked")).length === 1, "重试不能重复导出");
  });
}

await flow("浏览器痕迹：刷新/查找/缩放/打印与非文本区右键被拦截，输入框右键保留", async () => {
  await open("");
  const prevented = await js(`(() => {
    const k = (key, o = {}) => !window.dispatchEvent(new KeyboardEvent('keydown', { key, cancelable: true, bubbles: true, ...o }));
    const menu = (el) => !el.dispatchEvent(new MouseEvent('contextmenu', { cancelable: true, bubbles: true }));
    const input = document.querySelector('input') ?? Object.assign(document.body.appendChild(document.createElement('input')), {});
    return {
      f5: k('F5'), reload: k('r', { ctrlKey: true }), find: k('f', { metaKey: true }), zoom: k('=', { ctrlKey: true }), print: k('p', { ctrlKey: true }),
      wheel: !window.dispatchEvent(new WheelEvent('wheel', { ctrlKey: true, cancelable: true, bubbles: true })),
      menuBody: menu(document.querySelector('header')), menuInput: menu(input), copy: k('c', { ctrlKey: true }),
      select: getComputedStyle(document.body).userSelect,
    };
  })()`);
  for (const k of ["f5", "reload", "find", "zoom", "print", "wheel", "menuBody"]) assert(prevented[k] === true, `${k} 未被拦截`);
  assert(prevented.menuInput === false && prevented.copy === false, "输入框右键与复制不应被拦截");
  assert(prevented.select === "none", "非文本区应禁止误选");
});

await flow("全局快捷键：Ctrl+2 / Ctrl+1 切换模式，Ctrl+, 打开设置、Esc 关闭", async () => {
  await open("");
  await key("2", CTRL, "Digit2", 50);
  await waitFor(`document.querySelector('header [role="tab"][aria-selected="true"]').textContent.includes('项目')`, "项目模式");
  await key("1", CTRL, "Digit1", 49);
  await waitFor(`document.querySelector('header [role="tab"][aria-selected="true"]').textContent.includes('极速')`, "极速模式");
  await key(",", CTRL, "Comma", 188);
  await waitFor(`!!document.querySelector('aside[aria-label="设置与帮助"]')`, "设置抽屉");
  await key("Escape", 0, "Escape", 27);
  await waitFor(`!document.querySelector('aside[aria-label="设置与帮助"]')`, "设置关闭");
});

await flow("转为新项目：必经恢复码强保管（Esc 无效），完成后进入项目模式", async () => {
  await open("");
  await waitFor(text("合成估值表.xlsx"), "最近处理");
  await js(`[...document.querySelectorAll('section[aria-label="最近处理"] li')].find(l => l.textContent.includes('R8WD')).querySelectorAll('button').forEach(b => b.textContent === '转为新项目' && b.click())`);
  await waitFor(text("将批次 #R8WD 转为加密项目"), "转项目弹窗");
  const inputs = await js(`[...document.querySelectorAll('[role="dialog"] input')].map(i => i.type)`);
  assert(inputs.filter((t) => t === "password").length === 2, "应有口令与确认口令");
  await js(`(() => { const ps = [...document.querySelectorAll('[role="dialog"] input[type=password]')]; ps.forEach(p => p.setAttribute('data-p', '1')); return true; })()`);
  await js(`(() => { const ps = [...document.querySelectorAll('[role="dialog"] input[type=password]')]; for (const el of ps) { Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(el, '合成口令-654321'); el.dispatchEvent(new Event('input', { bubbles: true })); } return true; })()`);
  await clickText("转为项目", '[role="dialog"] button');
  await waitFor(text("请立即抄写并妥善保存恢复码"), "恢复码弹窗");
  await key("Escape", 0, "Escape", 27);
  await sleep(200);
  assert(await js(text("请立即抄写并妥善保存恢复码")), "恢复码弹窗不应被 Esc 关闭");
  await js(`document.querySelectorAll('[role="dialog"] input[type=checkbox]').forEach(c => c.click())`);
  await clickText("已保存，进入");
  await waitFor(`!!document.querySelector('[data-gate="subbar"]')`, "进入项目");
  const [req] = (await calls("quick_convert_to_project")).slice(-1);
  assert(req.batchId.endsWith("r8wd") && req.deleteQuickBatchAfterConvert === true, "转项目请求应携带批次并默认删除原记录");
});

async function confirmPerson() {
  await clickText("展开", '[role="group"][aria-label="低置信"] button[data-group-toggle]');
  const checkbox = rowCheckbox("幻星舟");
  await waitFor(text("疑似人名"), "人名提示");
  assert(await js(`${checkbox}.checked === false`), "人名提示必须默认保留");
  await js(`${checkbox}.click()`);
  assert(await js(`${checkbox}.checked`), "勾选人名未生效");
  assert((await dialogs()) === 0, "人名核对不应阻断导出");
  await waitFor(`!!${rowOf("幻星舟")}?.getAttribute('aria-label').includes('[人员')`, "人名登记进计划并分配代号");
}

await flow("极速模式：勾选疑似人名后直接导出", async () => {
  await open("ai=1");
  await drop(["/Users/demo/Desktop/合成人名.txt"]);
  await waitFor(text("低置信"), "极速摘要");
  await decide("星屿", false);
  await confirmPerson();
  await settled();
  await clickText("一键导出");
  await waitFor("window.__mockCalls.some(c => c.cmd === 'quick_export_masked')", "极速导出");
  assert((await planEdits()).some((r) => r.action === "toggle" && r.original === "幻星舟" && r.selected === true), "只应替换明确勾选的人名");
});

await flow("关闭人名提示后重新扫描回退规则，内存模式不变", async () => {
  await open("ai=1");
  await js(`document.querySelector('button[aria-label="设置与帮助"]').click()`);
  // 识别方式三档单选卡片（本机 16 GB 推荐精细识别），选「纯规则」。
  await waitFor(`document.querySelector('[data-recognition] label[data-mode="localLarge"] input')?.checked`, "识别方式卡片（所选精细识别）");
  await js(`document.querySelector('[data-recognition] label[data-mode="ruleOnly"] input').click()`);
  await waitFor(text("纯规则：人名容易漏识"), "规则提醒");
  assert((await calls("app_update_settings")).some((r) => r.recognitionMode === "ruleOnly" && r.personHints === undefined), "识别方式未按 recognitionMode 写入后端");
  assert(await js(`!document.querySelector('input[name="memoryOnlyMode"]').checked`), "误改了内存模式");
  await key("Escape", 0, "Escape", 27);
  await drop(["/Users/demo/Desktop/合成人名.txt"]);
  await waitFor(text("低置信"), "规则摘要");
  await clickText("展开", '[role="group"][aria-label="低置信"] button[data-group-toggle]');
  await waitFor(`!!${rowCheckbox("零号")}`, "规则可疑词");
  assert(!(await js(rowCheckbox("幻星舟"))), "已关闭仍有人名提示");
});

await flow("项目模式：解锁拖入，勾选疑似人名后导出，识别结果不提前写入项目", async () => {
  await open("ai=1");
  await clickText("项目", 'header [role="tab"]');
  await waitFor(text("解锁项目：合成尽调项目"), "解锁面板");
  await setInput('section[aria-label^="解锁项目"] input[type=password]', "合成口令-123456");
  await clickText("解锁打开");
  await waitFor(`!!document.querySelector('[data-gate="subbar"]')`, "已解锁");
  await drop(["/Users/demo/Desktop/合成股权转让协议.docx"]);
  await waitFor(`!!document.querySelector('[id="main"] > div:not([hidden]) section[aria-label="脱敏摘要"] [data-row]')`, "项目摘要");
  assert((await calls("entity_register_detected")).length === 0 && (await js(`window.__mock.entities.length`)) === 0, "扫描后不得提前写入项目词表");
  assert(await js(text("确认替换")) && await js(shortLocked("星屿")), "短简称应可在行内确认且锁住导出");
  await decide("星屿", true);
  await confirmPerson();
  await projectExport();
  const [req] = (await calls("doc_export_masked")).slice(-1);
  assert(req.planVersion === (await planVersion(req.scanSessionId)) && req.excludedOriginals === undefined && req.outputDir, "项目导出应只带计划版本");
  assert(await js(`window.__mock.entities.some(e => e.aliases[0].original === "幻星舟")`), "导出成功后才写入项目词表");
});

await flow("公用电脑内存模式：关闭被拦截时弹出不可跳过的提醒，确认销毁后清空内存记录再退出", async () => {
  await open("empty=1");
  await js(`document.querySelector('button[aria-label="设置与帮助"]').click()`);
  await waitFor(`!!document.querySelector('aside[aria-label="设置与帮助"] input[name="memoryOnlyMode"]')`, "设置");
  await js(`document.querySelector('aside[aria-label="设置与帮助"] input[name="memoryOnlyMode"]').click()`);
  await waitFor(`document.querySelector('header').textContent.includes('内存模式')`, "内存模式微标");
  await key("Escape", 0, "Escape", 27);
  await drop(["/Users/demo/Desktop/合成股权转让协议.docx"]);
  await waitFor(`!!document.querySelector('section[aria-label="脱敏摘要"] [data-row]')`, "摘要");
  await decide("星屿", false);
  await settled();
  await clickText("一键导出");
  await waitFor(text("关闭即销毁，需还原请先导出钥匙"), "内存模式完成提示");
  await js(`window.__mockCloseBlocked()`);
  await waitFor(text("关闭后将无法还原这 1 批临时文件"), "关闭拦截");
  await key("Escape", 0, "Escape", 27);
  await sleep(200);
  assert(await js(text("关闭后将无法还原这 1 批临时文件")), "关闭拦截不应被 Esc 跳过");
  assert(await js(`document.activeElement?.textContent.includes('导出钥匙')`), "默认焦点应在导出钥匙");
  await clickText("销毁并退出");
  await waitFor(`window.__mockCalls.some(c => c.cmd === 'app_quit')`, "退出");
  const clear = (await calls("quick_clear_all_batches")).slice(-1)[0];
  assert(clear.scope === "MemoryOnly", "放弃内存记录时只清空内存范围");
});

await flow("删除单条临时记录需确认", async () => {
  await open("");
  await waitFor(text("#M4TP"), "列表");
  await js(`document.querySelector('button[aria-label="立即销毁临时记录 #M4TP"]').click()`);
  await waitFor(text("立即销毁临时记录 #M4TP？"), "确认弹窗");
  await clickText("立即销毁");
  await waitFor(`!document.body.innerText.includes('#M4TP')`, "已删除");
});

await flow("首屏和设置只显示素稿品牌，不显示迁移提示", async () => {
  await open("");
  const clean = () => js(`!/暂不迁移|复制到素稿|旧版数据/i.test(document.body.textContent)`);
  assert((await js("document.title")) === "素稿 · VeilDraft", "窗口标题不对");
  assert(await clean(), "首页出现了旧称或迁移引导");
  await js(`document.querySelector('button[aria-label="设置与帮助"]').click()`);
  await waitFor(`!!document.querySelector('aside[aria-label="设置与帮助"]')`, "设置抽屉");
  assert(await clean(), "设置中出现了旧称或迁移引导");
  assert(await js(text(`版本 ${version} ·`)), "设置版本应与正式包一致");
});

const drawer = 'aside[aria-label="上下文对照"]';
const row = (word) => rowOf(word);
async function editTerm(from, to, kind, inDrawer = false) {
  if (inDrawer) await clickText("改词", drawer + " button");
  else await js(`${row(from)}.querySelector('button[aria-label="改词 ${from}"]').click()`);
  const input = '[role="dialog"] input';
  await waitFor(`!!document.querySelector('${input}')`, "词条修改框");
  assert(await js(`document.querySelector('${input}').value === '${from}' && document.querySelector('[role="dialog"] select').value === '${kind}'`), "未预填原词和类别");
  await setInput(input, to);
  await clickText("保存修改");
}

/** 用真实鼠标事件在 el（表达式）文字里从 word 首字拖到末字。 */
async function dragWord(el, word) {
  const [start, end] = await js(`(() => {
    const el = ${el};
    const i = el.textContent.indexOf(${JSON.stringify(word)});
    const at = (n, right) => {
      const walker = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
      while (walker.nextNode()) {
        const node = walker.currentNode;
        if (n >= node.length) { n -= node.length; continue; }
        const range = document.createRange();
        range.setStart(node, n);
        range.setEnd(node, n+1);
        const r = range.getBoundingClientRect();
        return { x: right ? r.right - 1 : r.left + 1, y: r.top + r.height/2 };
      }
    };
    return [at(i, false), at(i + ${JSON.stringify(word)}.length - 1, true)];
  })()`);
  const mouse = (type, point, buttons) => cdp("Input.dispatchMouseEvent", { type, ...point, button: "left", buttons, clickCount: 1 });
  await mouse("mousePressed", start, 1);
  await mouse("mouseMoved", end, 1);
  await mouse("mouseReleased", end, 0);
}
const pickBar = `document.querySelector('${drawer} [data-pick]')`;
/** 在抽屉第一条原文里拖选 word，等就地浮条出现并核对位置：贴选区下方 6px 或翻到上方，左右不出列表，计数栏不变形。 */
async function pickTerm(word) {
  await waitFor(`!!document.querySelector('${drawer} [data-original] mark')`, "上下文");
  const listTop = await js(`document.querySelector('${drawer} ol').getBoundingClientRect().top`);
  await dragWord(`document.querySelector('${drawer} [data-original]')`, word);
  await waitFor(`${pickBar}?.dataset.pick === 'valid' && ${pickBar}.querySelector('b')?.textContent === ${JSON.stringify(word)}`, "就地浮条");
  const geo = await js(`(() => {
    const s = getSelection().getRangeAt(0).getBoundingClientRect();
    const b = ${pickBar}.getBoundingClientRect();
    const ol = document.querySelector('${drawer} ol').getBoundingClientRect();
    return { below: b.top - s.bottom, above: s.top - b.bottom, inside: b.left >= ol.left && b.right <= ol.right };
  })()`);
  assert(await js(`document.querySelector('${drawer} ol').getBoundingClientRect().top === ${listTop}`), "浮条出现后列表不能跳动");
  assert((Math.abs(geo.below - 6) < 1.5 || Math.abs(geo.above - 6) < 1.5) && geo.inside, `浮条应贴选区 6px 且不出列表：${JSON.stringify(geo)}`);
  assert(await js(`document.querySelector('${drawer} [aria-live="polite"]').textContent.startsWith('共出现') && getComputedStyle(document.querySelector('${drawer} [data-drag-hint]')).visibility === 'hidden'`), "计数栏应保持稳态，提示行占位隐藏");
  assert(await js(`[document.documentElement, document.querySelector('${drawer}'), document.querySelector('${drawer} ol')].every(el => el.scrollWidth <= el.clientWidth && (el.tagName === 'OL' || el.scrollHeight <= el.clientHeight))`), "上下文溢出");
}
async function selectTerm(word) {
  await pickTerm(word);
  const action = await js(`(() => {
    const r = [...${pickBar}.querySelectorAll('button')].find(b => b.textContent === '确认改词').getBoundingClientRect();
    return { x: r.left + r.width/2, y: r.top + r.height/2 };
  })()`);
  const mouse = (type, point, buttons) => cdp("Input.dispatchMouseEvent", { type, ...point, button: "left", buttons, clickCount: 1 });
  await mouse("mousePressed", action, 1);
  await mouse("mouseReleased", action, 0);
  await waitFor(`${row(word)}?.getAttribute('aria-current') === 'true' && !!document.querySelector('${drawer} [data-original] mark')`, "切换到新词");
}

// ---------- VeilDraft 还原确认、项目粘贴摘要、全文补漏、批量导入、并入项目 ----------
const list = 'ul[aria-label^="还原核验明细"]';
const suspectRow = (id) => `document.querySelector('${list} [data-key="${id}"]')`;
async function unlockProject(query = "ai=1") {
  await open(query);
  await clickText("项目", 'header [role="tab"]');
  if (!query.includes("project=1")) {
    await waitFor(text("解锁项目：合成尽调项目"), "解锁面板");
    await setInput('section[aria-label^="解锁项目"] input[type=password]', "合成口令-123456");
    await clickText("解锁打开");
  }
  await waitFor(`!!document.querySelector('[data-gate="subbar"]')`, "已解锁");
}
/** 在全文正文第 block 段里程序化选中 word（可跨高亮片段）。 */
const selectIn = (block, word) =>
  js(`(() => {
    const el = document.querySelector('[data-fulltext-body] [data-text="${block}"]');
    const at = el.textContent.indexOf(${JSON.stringify(word)});
    if (at < 0) return false;
    const point = (n) => { const w = document.createTreeWalker(el, NodeFilter.SHOW_TEXT); while (w.nextNode()) { const t = w.currentNode; if (n <= t.length) return [t, n]; n -= t.length; } };
    const r = document.createRange();
    r.setStart(...point(at));
    r.setEnd(...point(at + ${JSON.stringify(word)}.length));
    const sel = getSelection(); sel.removeAllRanges(); sel.addRange(r);
    return true;
  })()`);

await flow("还原疑似项：默认全不勾选，仅唯一可推断项可勾选，Space 勾选后只提交所选", async () => {
  await open("");
  await drop(["/Users/demo/Desktop/合成股权转让协议_脱敏_K7Q2.docx"]);
  await waitFor(`!!${suspectRow("f0-s0")}`, "疑似项明细");
  assert((await js(`document.querySelectorAll('${list} input[type=checkbox]').length`)) === 2, "只有 2 处唯一可推断项应带复选框");
  assert(await js(`[...document.querySelectorAll('${list} input[type=checkbox]')].every(c => !c.checked)`), "疑似项必须默认不勾选");
  assert(await js(text("5 处疑似未还原，2 处可勾选确认")), "缺少全未勾选风险条");
  await js(`${suspectRow("f0-s1")}.focus()`);
  await key(" ", 0, "Space", 32);
  await waitFor(`!!document.querySelector('aside[aria-label="上下文对照"]')`, "不可确认项 Space 只打开抽屉");
  assert(await js(text("可能对应以下多个词条")) && !(await js(text("确认按建议还原这一处"))), "歧义项不应可确认");
  await js(`${suspectRow("f0-s0")}.focus()`);
  await key("Enter", 0, "Enter", 13);
  await waitFor(text("确认按建议还原这一处"), "可确认抽屉");
  assert(await js(text("所在句子")) && await js(`document.querySelector('aside[aria-label="上下文对照"] mark').textContent === "公司A"`), "抽屉缺少所在句子高亮");
  await js(`${suspectRow("f0-s0")}.focus()`);
  await key(" ", 0, "Space", 32);
  await waitFor(text("已确认 1 处，另 4 处保持原样"), "部分勾选风险条");
  assert(await js(text("（已勾选确认 1 处）")), "统计条未显示已勾选");
  await key("F7", 0, "F7", 118);
  await waitFor(`${suspectRow("f0-s1")}.getAttribute('aria-current') === 'true'`, "F7 跳到下一处疑似项");
  await key("Escape", 0, "Escape", 27);
  await waitFor(`!document.querySelector('aside[aria-label="上下文对照"]')`, "Esc 关闭抽屉");
  await clickText("一键还原");
  await waitFor(text("人工确认还原 1 处"), "完成态单列人工确认");
  const [req] = (await calls("quick_save_restored")).slice(-1);
  assert(JSON.stringify(req.confirmedSuspectIds) === '["f0-s0"]', `提交的确认项不对：${JSON.stringify(req.confirmedSuspectIds)}`);
  assert(await js(text("已还原并保存，另有 4 处疑似项建议人工核对")), "剩余疑似项未计入待核对");
});

await flow("还原疑似项：全选可确认项与反选，粘贴文字还原提交后复制写回结果", async () => {
  await open("");
  await js(`window.__mock.clipboard = '[公司A]签署合同'`);
  await key("v", CTRL, "KeyV", 86);
  await waitFor(`!!${suspectRow("f0-s0")}`, "文字还原预览");
  await clickText("全选可确认项");
  await waitFor(text("已勾选 2 处疑似项，点击「还原并复制」时将一并精确写回"), "预览提示条");
  await clickText("反选");
  await waitFor(`[...document.querySelectorAll('${list} input[type=checkbox]')].every(c => !c.checked)`, "反选");
  await js(`${suspectRow("f0-s2")}.querySelector('input').click()`);
  await clickText("还原并复制");
  await waitFor(text("已还原并复制，另有 4 处疑似项建议人工核对"), "文字还原完成");
  assert(await js(`window.__mock.clipboard.includes('星屿零号示例公司、云杉零号合成科技有限公司就标的资产')`), "剪贴板应为写回人工确认项后的正文");
  assert(JSON.stringify((await calls("quick_save_restored")).slice(-1)[0].confirmedSuspectIds) === '["f0-s2"]', "只应提交合并简写一项");
});

await flow("项目粘贴文字：进入同屏摘要（无输出到），确认短简称后脱敏并复制并记入批次", async () => {
  await unlockProject();
  await js(`window.__mock.clipboard = window.__mockSample + "\\n联系人幻星舟。"`);
  await key("v", CTRL, "KeyV", 86);
  await waitFor(text("脱敏并复制"), "项目文字摘要");
  assert((await calls("text_mask_inline")).length === 0, "不得再走盲替");
  assert(!(await js(text("输出到："))), "粘贴文字不应出现输出到文件夹");
  assert(await js(text("附代号提醒")) && await js(`!!${FOOT}?.querySelector('[data-numeric="amount"] select')`), "缺少附提醒或金额选择");
  await waitFor(shortLocked("星屿"), "短简称阻断");
  await clickText("确认替换");
  await waitFor(text("，确认后复制"), "风险条转为可复制");
  await confirmPerson();
  await settled();
  await clickText("脱敏并复制");
  await waitFor(text("已脱敏并复制"), "复制完成");
  const [req] = await calls("doc_export_masked_text");
  assert(req.planVersion === (await planVersion(req.scanSessionId)) && req.amountMode === "Mask", `导出请求不对：${JSON.stringify(req)}`);
  assert(await js(`window.__mock.clipboard.includes('[公司A]') && !window.__mock.clipboard.includes('幻星舟')`), "剪贴板应为脱敏文字（含勾选的人名）");
  assert(await js(`window.__mock.batches.length === 1`), "应记入一个外发批次");
});

await flow("项目粘贴文字：剪贴板写入失败时常驻警示，重试只写剪贴板不重复记账", async () => {
  await unlockProject();
  await js(`window.__mock.clipboard = '虚拟人甲与星屿零号示例公司签订合成协议。'`);
  await key("v", CTRL, "KeyV", 86);
  await waitFor(text("脱敏并复制"), "项目文字摘要");
  await clickText("确认替换");
  await js(`Object.defineProperty(window.__mock, "clipboard", { writable: false }) && true`);
  await settled();
  await clickText("脱敏并复制");
  await waitFor(text("已脱敏，复制失败，请勿粘贴原文"), "失败态");
  assert(await js(text("剪贴板可能仍是原文")), "缺少绛红警示条");
  await js(`Object.defineProperty(window.__mock, "clipboard", { writable: true }) && true`);
  await clickText("重试复制");
  await waitFor(text("已脱敏并复制"), "重试成功");
  assert((await calls("doc_export_masked_text")).length === 1, "重试不能重复提交批次");
});

await flow("项目粘贴含代号文字：勾选疑似项经人工确认提交写回并复制", async () => {
  await unlockProject();
  await js(`window.__mock.clipboard = '[公司A]与[人员A]签订协议'`);
  await key("v", CTRL, "KeyV", 86);
  await waitFor(`!!${suspectRow("f0-s0")}`, "项目文字还原预览");
  await js(`${suspectRow("f0-s0")}.querySelector('input').click()`);
  await clickText("还原并复制");
  await waitFor(text("已还原并复制，另有 4 处疑似项建议人工核对"), "还原完成");
  const [req] = await calls("doc_commit_restored_text");
  assert(JSON.stringify(req.confirmedSuspectIds) === '["f0-s0"]', "应提交勾选项");
  assert(await js(`window.__mock.clipboard.includes('另：星屿零号示例公司应在月底前确认')`), "剪贴板应含写回后的原词");
});

await flow("全文补漏（极速）：多文件切换清选区、关键词检索跳转、划词补录落成计划编辑并刷新高亮与摘要", async () => {
  await open("");
  await drop(["/Users/demo/Desktop/合成股权转让协议.docx", "/Users/demo/Desktop/合成估值表.xlsx"]);
  await waitFor(`!!document.querySelector('section[aria-label="脱敏摘要"] [data-row]')`, "摘要");
  await clickText("全文补漏");
  await waitFor(`!!document.querySelector('[data-fulltext-body] [data-text]')`, "全文");
  assert(await js(`!!document.querySelector('[data-fulltext-body] [data-tag="[公司A]"]')`), "将替换词应带代号标签");
  assert(await js(`document.querySelector('[data-fulltext-body] button[title^="已显示 80/132 段"]') !== null`), "应按 80 段分页");
  await setInput('input[aria-label^="搜索原文关键词"]', "虚拟人甲");
  await waitFor(`!!document.querySelector('[data-match]')`, "搜索命中");
  assert(await js(`document.querySelector('[title^="共 "]').title === "共 127 处匹配（涉及 127 段）"`), "命中统计不对");
  await js(`document.querySelector('input[aria-label^="搜索原文关键词"]').focus()`);
  await key("Enter", 0, "Enter", 13);
  await waitFor(`document.querySelector('[title^="共 "]').textContent.startsWith("2/")`, "Enter 跳下一处");
  await key("Escape", 0, "Escape", 27);
  await waitFor(`!document.querySelector('[data-match]')`, "Esc 清空搜索");
  await selectIn(2, "启明新能源科技");
  await waitFor(text("补录“启明新能源科技”为："), "第一份文件的划词");
  await js(`(() => { const s = document.querySelector('select[aria-label="切换文件"]'); s.value = 'f1'; s.dispatchEvent(new Event('change', { bubbles: true })); return true; })()`);
  await waitFor(text("利润表 C3"), "切换到第二份文件");
  assert(!(await js(text("补录“启明新能源科技”为："))), "切换文件后仍保留上一份文件的划词");
  await js(`(() => { const s = document.querySelector('select[aria-label="切换文件"]'); s.value = 'f0'; s.dispatchEvent(new Event('change', { bubbles: true })); return true; })()`);
  await waitFor(text("本次拟收购启明新能源科技"), "切回");
  await js(`(() => { const a = document.querySelector('[data-text="0"]').firstChild, b = document.querySelector('[data-text="1"]').lastChild; const r = document.createRange(); r.setStart(a.firstChild ?? a, 0); r.setEnd(b.firstChild ?? b, 1); getSelection().removeAllRanges(); getSelection().addRange(r); return true; })()`);
  await waitFor(text("请只选中单个词条（同一段内、不超过 120 字）。"), "跨段提示");
  await selectIn(2, "启明新能源科技");
  await waitFor(text("补录“启明新能源科技”为："), "划词补录条");
  await clickText("加入替换");
  await waitFor(text("已补录“启明新能源科技”（公司），文中"), "补录吐司");
  await waitFor(`[...document.querySelectorAll('[data-text="2"] span[title]')].some(e => e.textContent === "启明新能源科技" && e.title.startsWith("将替换为"))`, "全文高亮已刷新");
  const viewCalls = await calls("quick_get_scan_document");
  assert(viewCalls.some((c) => c.selection?.original === "启明新能源科技" && c.selection.blockIndex === 2), "应先只读复核选区");
  assert((await planEdits()).some((r) => r.action === "add_term" && r.original === "启明新能源科技" && r.kind === "Company"), "补录应落成计划补录");
  await clickText("返回摘要");
  await waitFor(`!!${row("启明新能源科技")}`, "摘要出现补录词");
  await decide("星屿", false);
  await settled();
  await clickText("一键导出");
  await waitFor("window.__mockCalls.some(c => c.cmd === 'quick_export_masked')", "导出");
  const [req] = await calls("quick_export_masked");
  assert(req.planVersion === (await planVersion(req.quickSessionId)) && req.extraManualTerms === undefined, "补录词应随计划版本提交");
});

await flow("全文补漏（项目）：Ctrl+Shift+F 切换，已取消的词划选后恢复，新词进本批计划、导出成功后才写入项目", async () => {
  await unlockProject();
  await drop(["/Users/demo/Desktop/合成股权转让协议.docx"]);
  await waitFor(`!!${row("虚拟人甲")}`, "项目摘要");
  await js(`${rowCheckbox("虚拟人甲")}.click()`);
  await waitFor(`!${rowCheckbox("虚拟人甲")}.checked`, "取消勾选");
  await key("f", CTRL | 8, "KeyF", 70);
  await waitFor(`!!document.querySelector('[data-fulltext-body] [data-text]')`, "全文");
  await waitFor(`[...document.querySelectorAll('[data-text="0"] span[title]')].some(e => e.textContent === "虚拟人甲" && e.title === "已取消替换（保留原文）")`, "已取消的词应为灰虚线");
  await selectIn(0, "虚拟人甲");
  await waitFor(text("补录“虚拟人甲”为："), "划词");
  await clickText("加入替换");
  await waitFor(text("已补录“虚拟人甲”"), "恢复提示");
  await selectIn(2, "启明新能源科技");
  await waitFor(text("补录“启明新能源科技”为："), "划词新词");
  await clickText("加入替换");
  await waitFor(text("已补录“启明新能源科技”（公司）"), "登记新词");
  assert((await calls("entity_add")).length === 0, "补录不得提前写入项目词表");
  const edits = (await planEdits()).map((r) => `${r.action}:${r.original}`);
  assert(edits.includes("toggle:虚拟人甲") && edits.includes("add_term:启明新能源科技"), `计划编辑不对：${edits}`);
  await key("f", CTRL | 8, "KeyF", 70);
  await waitFor(`!!${row("启明新能源科技")} && ${rowCheckbox("虚拟人甲")}.checked`, "回到摘要并已勾选");
});

await flow("项目词表批量导入：粘贴预检四态、短简称提示、确认后一次写入", async () => {
  await unlockProject("project=1&seed=1");
  await clickText("词表", '[data-gate="subbar"] [role="tab"]');
  await clickText("批量导入");
  await waitFor(text("批量导入词条"), "导入弹窗");
  assert(await js(`document.activeElement?.tagName === 'TEXTAREA'`), "应自动聚焦粘贴框");
  await setInput('[role="dialog"] textarea', "启明投资管理有限公司,公司,启明投资;启明\n星屿零号示例公司,公司,星屿示例\n虚拟人甲,人员\n[公司A],公司");
  await clickText("检查导入内容");
  await waitFor(text("批量导入 · 检查结果"), "预检");
  for (const t of ["新增", "追加别称", "重复跳过", "冲突跳过", "两字以内短简称导入后会标为「待确认」"]) assert(await js(text(t)), `缺少：${t}`);
  await clickText("确认导入（共 2 项）");
  await waitFor(text("已导入 1 条新词条、补充 1 条别称，跳过 2 条重复或冲突项"), "导入吐司");
  assert(await js(text("启明投资管理有限公司")), "词表未刷新");
  const [req] = await calls("entity_commit_bulk_import");
  assert(req.skipConflicts === true && typeof req.expectedRevision === "number", "提交参数不对");
});

await flow("项目词表批量导入：文件导入识别表头，项目刚有变化时提示重新检查", async () => {
  await unlockProject("project=1&seed=1");
  await clickText("词表", '[data-gate="subbar"] [role="tab"]');
  await clickText("批量导入");
  await clickText("导入文件", '[role="dialog"] [role="tab"]');
  await clickText("选择 .txt 或 .csv 文件");
  await waitFor(text("合成词表.csv"), "已选文件");
  await clickText("检查导入内容");
  await waitFor(text("已跳过表头"), "表头");
  await js(`window.__mock.revision += 1`);
  await clickText("确认导入（共 3 项）");
  await waitFor(text("项目刚刚有更新"), "版本冲突（显示后端原文标题）");
  await clickText("重新检查");
  await waitFor(text("确认导入（共 3 项）"), "重新检查后可导入");
});

await flow("极速批次并入已有项目：当前已解锁项目直接比对，冲突默认保护目标项目，并入后切到项目模式", async () => {
  await unlockProject("project=1&seed=1");
  await clickText("极速", 'header [role="tab"]');
  await waitFor(text("#K7Q2"), "最近处理");
  await js(`[...document.querySelectorAll('section[aria-label="最近处理"] li')].find(l => l.textContent.includes('K7Q2')).querySelectorAll('button').forEach(b => b.textContent === '并入项目' && b.click())`);
  await waitFor(text("将极速记录 #K7Q2 并入已有项目"), "并入弹窗");
  assert(await js(text("当前已解锁")), "已解锁项目应标注");
  await clickText("比对词条");
  await waitFor(text("发现 2 处与目标项目不一致的词条"), "冲突");
  assert(await js(`[...document.querySelectorAll('[role="dialog"] input[type=radio]:checked')].length === 2`), "每条冲突都应默认选中推荐项");
  await js(`[...document.querySelectorAll('[role="dialog"] label')].find(l => l.textContent.startsWith('暂不并入')).querySelector('input').click()`);
  await clickText("确认并入项目「合成尽调项目」");
  await waitFor(`document.querySelector('header [role="tab"][aria-selected="true"]').textContent.includes('项目')`, "切到项目模式");
  await waitFor(text("已将极速批次 #K7Q2 并入项目「合成尽调项目」"), "并入吐司");
  const [req] = await calls("quick_merge_to_project");
  assert(JSON.stringify(req.conflictResolutions) === JSON.stringify([{ conflictId: "mc-0", action: "SkipIncomingEntity" }, { conflictId: "mc-1", action: "KeepTargetAllowlist" }]) && req.deleteQuickBatchAfterMerge === true, `处置不对：${JSON.stringify(req.conflictResolutions)}`);
});

await flow("极速批次并入已有项目：未解锁时在弹窗内解锁后继续；导出完成页也有入口", async () => {
  await open("");
  await drop(["/Users/demo/Desktop/合成股权转让协议.docx"]);
  await waitFor(`!!document.querySelector('section[aria-label="脱敏摘要"] [data-row]')`, "摘要");
  await decide("星屿", false);
  await settled();
  await clickText("一键导出");
  await waitFor(text("已导出 1 份"), "导出完成");
  await js(`document.querySelector('[data-gate="actionbar"] [aria-label="更多"]').click()`);
  await clickText("并入已有项目", '[role="menuitem"]');
  await waitFor(text("解锁「合成尽调项目」后继续"), "内嵌解锁");
  await setInput('[role="dialog"] input[type=password]', "合成口令-123456");
  await clickText("解锁打开");
  await waitFor(text("当前已解锁"), "解锁成功");
  await clickText("比对词条");
  await waitFor(text("未发现简称或放行规则冲突"), "无冲突比对");
  await clickText("确认并入项目「合成尽调项目」");
  await waitFor(`document.querySelector('header [role="tab"][aria-selected="true"]').textContent.includes('项目')`, "切到项目模式");
});

await cdp("Emulation.setDeviceMetricsOverride", { width: 880, height: 600, deviceScaleFactor: 1.5, mobile: false });
// ---------- 地区名替换（由计划驱动；分组头统一「全选 / 取消全选」） ----------
const regionSwitch = (label) => `[...document.querySelectorAll('[id="main"] > div:not([hidden]) section[aria-label="脱敏摘要"] button[data-select-all="region"]')].find(b => b.textContent.trim() === ${JSON.stringify(label)})`;
const regionGroup = `document.querySelector('[id="main"] > div:not([hidden]) section[aria-label="脱敏摘要"] [role="group"][aria-label="地区名"]')`;

async function confirmRegions(link = false) {
  await waitFor(text("同时替换含这些地名的公共机构？"), "地区轻确认");
  const box = `document.querySelector('[role="dialog"] input[type=checkbox]')`;
  assert(await js(`${box}.checked`), "联动应默认勾选");
  if (!link) await js(`${box}.click()`);
  await js(`document.querySelector('[role="dialog"] [data-autofocus]').click()`);
  await waitFor(`!document.querySelector('[role="dialog"]')`, "轻确认关闭");
  await settled();
}

await flow("极速改词（MaskPlan）：全称原号改名、简称跟随且代号不变；零命中拒绝；划选修正；合并为同一主体", async () => {
  await open("ai=1");
  await drop(["/Users/demo/Desktop/合成股权转让协议.docx"]);
  await waitFor(`!!${row("虚拟人甲")}`, "摘要");
  await editTerm("星屿零号示例公司", "星屿零号", "Company");
  await waitFor(`!!${row("星屿零号")}`, "改名后的全称");
  const rename = (await planEdits()).find((r) => r.action === "rename_full");
  assert(rename && rename.original === "星屿零号" && /^[0-9a-f]{32}$/.test(rename.entityId) && rename.kind === undefined, `改名请求不对：${JSON.stringify(rename)}`);
  const terms = await js(`[...window.__mockPlans.values()].pop().entities.find(e => e.full === "星屿零号").terms.map(t => t.original + t.previewTag)`);
  assert(await js(`${row("星屿零号")}.getAttribute('aria-label').includes('[公司A]') && !${row("星屿零号示例公司")}`) && terms.includes("星屿[公司A简称]"), `改名后应原号保留代号、简称跟随：${terms}`);
  await editTerm("虚拟人甲", "虚拟人乙", "Person");
  await waitFor(text("输入信息或规则格式有误"), "零命中被拒");
  assert(await js(`${rowCheckbox("虚拟人甲")}.checked && !${row("虚拟人乙")}`), "零命中改词不应改动计划");
  await clickText("取消", '[role="dialog"] button');
  await js(`${row("虚拟人甲")}.querySelector('button[aria-label="看原文 虚拟人甲"]').click()`);
  await selectTerm("虚拟人");
  assert(await js(`!${row("虚拟人甲")} && ${row("虚拟人")}.getAttribute('aria-label').includes('[人员A]')`), "划选修正应原号改名");
  await js(`document.querySelector('${drawer} [aria-label="关闭（Esc）"]').click()`);
  await js(`${row("云杉零号合成科技有限公司")}.querySelector('[aria-haspopup="menu"]').click()`);
  await clickText("合并到…", '[role="menuitem"]');
  await waitFor(text("合并为同一主体"), "合并弹窗");
  await clickText("合并", '[role="dialog"] button');
  await waitFor(`${row("云杉零号合成科技有限公司")}?.getAttribute('aria-label').includes('[公司A曾用名]')`, "合并后共用目标代号");
  assert((await planEdits()).some((r) => r.action === "merge_entities" && r.targetForm === "Former"), "合并应落成计划编辑");
  await decide("星屿", false);
  await settled();
  await clickText("一键导出");
  await waitFor(text("已导出 1 份"), "极速导出");
  const [req] = await calls("quick_export_masked");
  assert(req.planVersion === (await planVersion(req.quickSessionId)), "导出应带改词后的计划版本");
});

await flow("拖选竞态：选区已清空但 selectionchange 尚未送达，Enter 不写计划", async () => {
  await open("ai=1");
  await drop(["/Users/demo/Desktop/合成股权转让协议.docx"]);
  await waitFor(`!!${row("星屿")}`, "摘要");
  await js(`${row("星屿")}.click()`);
  await pickTerm("星屿零号");
  await js(`(() => {
    getSelection().removeAllRanges();
    document.body.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
  })()`);
  await settled();
  assert(!(await planEdits()).length, "选区已清空却改写了计划");
});

await flow("拖选竞态：按键已处理、输入控件、弹窗、忙碌与同文异处均不误确认", async () => {
  await open("ai=1");
  await drop(["/Users/demo/Desktop/合成股权转让协议.docx"]);
  await waitFor(`!!${row("星屿")}`, "摘要");
  await js(`${row("星屿")}.click()`);
  await pickTerm("星屿零号");
  // 手动补送迟到的 selectionchange，未换选区时浮条须保持。已拦截与编辑中的 Enter 都不能写。
  await js(`(() => {
    document.dispatchEvent(new Event("selectionchange"));
    const enter = (opts = {}) => new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true, ...opts });
    document.addEventListener("keydown", e => e.preventDefault(), { once: true });
    document.body.dispatchEvent(enter());
    for (const opts of [{ isComposing: true }, { repeat: true }, { ctrlKey: true }]) document.body.dispatchEvent(enter(opts));
    document.querySelector('${drawer} input').dispatchEvent(enter());
  })()`);
  await settled();
  assert(!(await planEdits()).length && await js(`!!${pickBar}`), "被拦截的按键不应写入或收起浮条");
  // 将同样文字选到“脱敏后”行，赶在 selectionchange 之前点旧按钮。
  await js(`(() => {
    const p = document.querySelector('${drawer} li p:nth-of-type(3)');
    const r = document.createRange();
    r.setStart(p.querySelector('mark').firstChild, 0);
    r.setEnd(p.querySelector('mark').nextSibling, 2);
    getSelection().removeAllRanges();
    getSelection().addRange(r);
    if (getSelection().toString() !== '星屿零号') throw new Error("同文异处选区不符");
    ${pickBar}.querySelector('button').click();
  })()`);
  await settled();
  assert(!(await planEdits()).length && await js(`!${pickBar}`), "同文异处不能用旧按钮确认");
  await pickTerm("星屿零号");
  await clickText("改词", drawer + " button");
  await waitFor(`!!document.querySelector('[role=dialog] input')`, "改词弹窗");
  await key("Enter", 0, "Enter", 13);
  assert(!(await planEdits()).length && (await dialogs()) === 1, "弹窗 Enter 不应触发抽屉改词");
  await clickText("取消", '[role=dialog] button');
  await waitFor(`!document.querySelector('[role=dialog]')`, "关弹窗");
  await pickTerm("星屿零号");
  assert(await js(`(async () => {
    ${rowCheckbox("虚拟人甲")}.click();
    await new Promise(resolve => setTimeout(resolve, 0));
    const hidden = !${pickBar} && getComputedStyle(document.querySelector('${drawer} [data-drag-hint]')).visibility === "hidden";
    document.body.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
    return window.__planBusy && hidden;
  })()`), "计划写入中应收起浮条和提示");
  await settled();
  const edits = await planEdits();
  assert(edits.length === 1 && edits[0].action === "toggle", "忙碌中不应额外改词");
});

await flow("原文拖选修正引导：点行直开原文、常驻提示、就地浮条、无效选区灰字、Esc 两层、弹窗导流、Enter 确认非全称改词并跟进新词", async () => {
  await open("ai=1");
  await drop(["/Users/demo/Desktop/合成股权转让协议.docx"]);
  await waitFor(`!!${row("虚拟人甲")}`, "摘要");
  assert(await js(`${row("虚拟人甲")}.querySelector('button[aria-label="看原文 虚拟人甲"]').title === '查看原文，可拖选修正'`), "「看原文」悬停应提示可拖选修正");
  // 点词条文字直开原文；状态标签与勾选框不触发。
  await js(`${row("星屿")}.querySelector('[data-tag]').click()`);
  assert(await js(`!document.querySelector('${drawer}')`), "点状态标签不应打开原文");
  await js(`${row("虚拟人甲")}.querySelector('span').click()`);
  await waitFor(`document.querySelector('${drawer} p[title]')?.title === '虚拟人甲' && !!document.querySelector('${drawer} [data-original] mark')`, "点词条直开原文");
  const hint = `document.querySelector('${drawer} [data-drag-hint]')`;
  assert(await js(`${hint}.textContent === '多截少截？在原文里拖选正确的词' && getComputedStyle(${hint}).visibility === 'visible'`), "可改词时应常驻拖选提示");
  const reads = (await calls("quick_get_context_samples")).length;
  await js(`${row("虚拟人甲")}.click()`);
  await sleep(150);
  assert((await calls("quick_get_context_samples")).length === reads && (await js(`!document.querySelector('${drawer}').textContent.includes('正在读取上下文')`)), "点已打开的同一词不应重新读取");
  // 跨片段扩选中不弹，松开 Shift 才给提示，迟到的 selectionchange 不能误收起。
  await js(`(() => {
    const [first, second] = document.querySelectorAll('${drawer} [data-original]');
    const r = document.createRange();
    r.setStart(first.querySelector("mark").firstChild, 0);
    r.setEnd(second.querySelector("mark").firstChild, 2);
    getSelection().removeAllRanges();
    getSelection().addRange(r);
    document.dispatchEvent(new Event("selectionchange"));
  })()`);
  assert(await js(`!${pickBar}`), "扩选中不弹浮条");
  await key("Shift", 0, "ShiftLeft", 16);
  await waitFor(`${pickBar}?.dataset.pick === 'invalid'`, "跨片段松开 Shift 后提示");
  await js(`document.dispatchEvent(new Event("selectionchange"))`);
  await settled();
  assert(await js(`${pickBar}?.dataset.pick === 'invalid'`), "跨片段提示不应被迟到的选区事件收起");
  await key("Escape", 0, "Escape", 27);
  // 落在「脱敏后」行：灰字提示，不静默。
  await dragWord(`document.querySelector('${drawer} li p:nth-of-type(3)')`, "签订本合成协议");
  await waitFor(`${pickBar}?.dataset.pick === 'invalid' && ${pickBar}.textContent === '请在同一条原文里拖选'`, "无效选区灰字");
  await key("Escape", 0, "Escape", 27);
  await waitFor(`!${pickBar} && getSelection().isCollapsed`, "第一次 Esc 收起选区");
  assert(await js(`!!document.querySelector('${drawer}')`), "第一次 Esc 不应关抽屉");
  await key("Escape", 0, "Escape", 27);
  await waitFor(`!document.querySelector('${drawer}')`, "第二次 Esc 关抽屉");
  // 「改词」弹窗导流：只在改已有且有命中的词时出现。
  await clickText("补充词条");
  await waitFor(`!!document.querySelector('[role="dialog"] input')`, "补充弹窗");
  assert(await js(`!document.querySelector('[role="dialog"] [data-drag-entry]')`), "手动补充不应出现「去原文拖选」");
  await clickText("取消", '[role="dialog"] button');
  await js(`${row("虚拟人甲")}.querySelector('button[aria-label="改词 虚拟人甲"]').click()`);
  await waitFor(`document.querySelector('[role="dialog"] [data-drag-entry]')?.textContent.includes('只是多截或少截几个字？')`, "弹窗导流");
  await clickText("去原文拖选", '[role="dialog"] button');
  await waitFor(`!document.querySelector('[role="dialog"]') && document.querySelector('${drawer} p[title]')?.title === '虚拟人甲' && ${hint}?.classList.contains('vd-flash')`, "关弹窗、开抽屉并轻闪提示");
  await key("Escape", 0, "Escape", 27);
  await waitFor(`!document.querySelector('${drawer}')`, "关抽屉");
  // 非全称（简称）拖选改词：Enter 确认，抽屉跟到新词、新行高亮并轻提示。
  await js(`${row("星屿")}.querySelector('span').click()`);
  await waitFor(`document.querySelector('${drawer} p[title]')?.title === '星屿'`, "简称抽屉");
  assert(await js(`!${hint}?.classList.contains('vd-flash')`), "切换词条后不应重放上一词的提示动画");
  await pickTerm("星屿零号");
  assert(await js(`${pickBar}.querySelector('del').textContent === '星屿'`), "浮条应显示 旧词 → 新词");
  await key("Enter", 0, "Enter", 13);
  await waitFor(text("已改为“星屿零号”"), "改词轻提示");
  await waitFor(`document.querySelector('${drawer} p[title]')?.title === '星屿零号' && ${row("星屿零号")}?.getAttribute('aria-current') === 'true'`, "抽屉跟到新词");
  // 「星屿」是未确认的短简称（未勾选），只补录新词、不需再取消原词。
  const edits = await planEdits();
  assert(edits.length === 1 && edits[0].action === "add_term" && edits[0].original === "星屿零号", `简称改词应补录新词：${JSON.stringify(edits)}`);
});

await flow("项目拖选：必替词禁改，已勾选简称先补新词再取消原词，定位最终计划", async () => {
  await unlockProject("project=1&block=1");
  await drop(["/Users/demo/Desktop/合成股权转让协议.docx"]);
  const blocked = "星屿零号示例公司";
  await waitFor(`!!${row(blocked)}`, "项目摘要");
  await js(`${row(blocked)}.click()`);
  await waitFor(`!!document.querySelector('${drawer} [data-original]')`, "必替词上下文");
  await dragWord(`document.querySelector('${drawer} [data-original]')`, "星屿零号");
  await key("Enter", 0, "Enter", 13);
  await settled();
  assert(await js(`!document.querySelector('${drawer} [data-drag-hint]') && !${pickBar}`) && !(await planEdits()).length, "必替词不得拖选改词");
  await decide("星屿", true);
  await js(`${row("星屿")}.click()`);
  await waitFor(`document.querySelector('${drawer} p[title]')?.title === '星屿'`, "简称原文");
  await selectTerm("星屿零号");
  const [add, off] = (await planEdits()).slice(-2);
  assert(add?.action === "add_term" && add.original === "星屿零号" && off?.action === "toggle" && off.original === "星屿" && !off.selected, "已勾选简称改词操作顺序错误");
  assert(await js(`${rowCheckbox("星屿零号")}.checked && !${rowCheckbox("星屿")}.checked && ${text("已改为“星屿零号”")}`), "最终计划应勾选新词、取消原词并提示");
});

await flow("项目改词与补录只进本批计划、导出成功后才写入项目；全局黑名单词不能取消也不能改词", async () => {
  await unlockProject("project=1&block=1");
  await drop(["/Users/demo/Desktop/合成股权转让协议.docx"]);
  await waitFor(`!!${row("虚拟人甲")}`, "项目摘要");
  const blocked = "星屿零号示例公司";
  assert(await js(`${rowCheckbox(blocked)}.disabled && ${rowCheckbox(blocked)}.checked && ${row(blocked)}.textContent.includes('必须替换') && ${row(blocked)}.querySelector('button[aria-label="改词 ${blocked}"]').disabled`), "黑名单词应禁勾、禁改并明示原因");
  assert(await js(`${rowCheckbox(blocked)}.title === "全局黑名单词，必须替换"`), "黑名单禁勾缺少原因");
  await editTerm("虚拟人甲", "虚拟人", "Person");
  await waitFor(`!!${row("虚拟人")}`, "改名");
  await clickText("补充词条");
  await setInput('[role="dialog"] input', "启明新能源科技");
  await clickText("加入本批替换");
  await waitFor(`!!${row("启明新能源科技")}`, "补录");
  assert(!(await calls("entity_add")).length && !(await calls("entity_retire")).length && (await js(`window.__mock.entities.length`)) === 0, "导出前不得写入项目词表");
  await decide("星屿", true);
  await projectExport();
  assert(await js(`["虚拟人", "启明新能源科技"].every(w => window.__mock.entities.some(e => e.aliases[0].original === w))`), "导出成功后应写入项目词表");
});

await flow("导出复查：未登记疑似词退回摘要（不弹灰框）、默认替换并带位置，可一键全改保留后重导", async () => {
  await open("review=1");
  await drop(["/Users/demo/Desktop/合成股权转让协议.docx"]);
  await waitFor(`!!document.querySelector('section[aria-label="脱敏摘要"] [data-row]')`, "摘要");
  await decide("星屿", false);
  await settled();
  await clickText("一键导出");
  await waitFor(`!!document.querySelector('[data-review-banner]')`, "复查退回条");
  assert((await dialogs()) === 0, "未登记疑似词不应弹窗");
  assert(await js(`${rowCheckbox("启明新能源科技")}.checked && ${row("启明新能源科技")}.textContent.includes('复查新增') && ${row("启明新能源科技")}.closest('[role="group"]').getAttribute('aria-label') === '复查新发现'`), "复查新词应默认勾选并单独成组");
  assert(await js(`${row("启明新能源科技")}.querySelector('[title^="位置："]').title.includes('第3段')`), "复查新词缺少位置");
  await clickText("全改保留");
  await waitFor(`!${rowCheckbox("启明新能源科技")}.checked`, "已改为保留");
  await settled();
  await clickText("一键导出");
  await waitFor(text("已导出 1 份"), "重导成功");
  const exports = await calls("quick_export_masked");
  assert(exports.length === 2 && exports[1].planVersion > exports[0].planVersion, "重导应使用退回后的新计划版本");
});

await flow("已登记残留：按代号聚合、带真实词条与上下文，放行在本批内累积，不会乒乓", async () => {
  await open("residue=1");
  await drop(["/Users/demo/Desktop/合成股权转让协议.docx"]);
  await waitFor(`!!${regionSwitch("全选")}`, "地区分组头");
  await js(`${regionSwitch("全选")}.click()`);
  await confirmRegions();
  await decide("星屿", false);
  await settled();
  await clickText("一键导出");
  await waitFor(`!!document.querySelector('[aria-label="残留明细"] li')`, "第一次残留");
  assert(await js(`document.querySelector('[aria-label="残留明细"]').textContent.includes('合成市') && !!document.querySelector('[aria-label="残留明细"] mark')`), "应展示真实词条与上下文");
  await js(`document.querySelector('[aria-label="放行 合成市"]').click()`);
  await clickText("放行所选");
  await settled();
  await clickText("放行并导出");
  await waitFor(text("星屿零号示例公司（盖章页）"), "第二次残留");
  assert(await js(`document.querySelector('[aria-label="放行 1,250,000.00"]').disabled && document.querySelector('[aria-label="放行 1,250,000.00"]').title === "金额不能放行"`), "金额不可放行且需说明原因");
  await js(`document.querySelector('[aria-label="放行 星屿零号示例公司"]').click()`);
  await clickText("放行所选");
  await settled();
  await clickText("放行并导出");
  await waitFor(text("已导出 1 份"), "累积放行后导出成功");
  const allow = (await calls("quick_export_masked")).map((r) => r.confirmedPublicResidueAllow);
  assert(JSON.stringify(allow) === JSON.stringify([[], ["[地区C]"], ["[地区C]", "[公司A]"]]), `放行应在本批内累积：${JSON.stringify(allow)}`);
});

await flow("Word 内嵌表格：默认联动脱敏；与普通附件并存时只能一起剥离或排除；全部排除提示无可导出文件", async () => {
  await open("");
  await drop(["/Users/demo/Desktop/合成内嵌表附件说明.docx", "/Users/demo/Desktop/合成内嵌表协议.docx"]);
  await waitFor(`!!document.querySelector('footer[data-gate="actionbar"] input[type="radio"]')`, "风险面板自动展开");
  const card = (file, title) => `[...document.querySelectorAll('footer[data-gate="actionbar"] li')].find(l => l.textContent.includes(${JSON.stringify(file)}) && l.textContent.includes(${JSON.stringify(title)}))`;
  const choice = (file, title, label) => `[...${card(file, title)}.querySelectorAll('label')].find(l => l.textContent === ${JSON.stringify(label)}).querySelector('input')`;
  assert(await js(`${choice("附件说明", "内嵌表格", "联动脱敏")}.disabled && ${choice("协议", "内嵌表格", "联动脱敏")}.checked`), "联动脱敏默认与禁用态不对");
  await decide("星屿", false);
  assert(await js(text("有 1 项需处理，暂不能导出")), "普通附件应阻断");
  await js(`${choice("附件说明", "内嵌附件", "剥离附件")}.click()`);
  await waitFor(`${choice("附件说明", "内嵌表格", "剥离附件")}.checked`, "剥离附件同步到内嵌表格");
  await settled();
  await clickText("一键导出");
  await waitFor(text("已导出 2 份"), "导出成功");
  const [req] = (await calls("quick_export_masked")).slice(-1);
  const [a, b] = req.filePolicies;
  assert(a.olePolicy === "StripEmbeddedOle" && a.embeddedWorkbookPolicy === "StripEmbeddedOle" && !b.olePolicy && !b.embeddedWorkbookPolicy, `内嵌策略不对：${JSON.stringify(req.filePolicies)}`);
  await open("");
  await drop(["/Users/demo/Desktop/合成内嵌表附件说明.docx"]);
  await waitFor(`!!document.querySelector('footer[data-gate="actionbar"] input[type="radio"]')`, "风险面板");
  await js(`${choice("附件说明", "内嵌表格", "排除此文件")}.click()`);
  await waitFor(text("当前没有可导出文件"), "无可导出文件");
  assert(await js(`[...document.querySelectorAll('footer[data-gate="actionbar"] button')].find(b => b.textContent.includes('一键导出')).disabled`), "无可导出文件时主按钮应禁用");
});

await flow("地区名（极速）：默认保留、默认展开置底，分组头全选 → 机构内残留按代号拦下 → 同时替换机构后导出，再取消全选", async () => {
  await open("");
  await drop(["/Users/demo/Desktop/合成股权转让协议.docx", "/Users/demo/Desktop/合成估值表.xlsx"]);
  await waitFor(`!!${regionGroup}`, "地区名分组");
  const groups = await js(`[...document.querySelectorAll('section[aria-label="脱敏摘要"] [role="group"]')].map(g => g.getAttribute('aria-label'))`);
  assert(groups.indexOf("地区名") === groups.indexOf("公共机构") + 1, `地区名应紧跟公共机构：${groups}`);
  assert(await js(`${regionGroup}.querySelectorAll('[data-row]').length === 3 && ${regionGroup}.querySelector('[data-group-head]').innerText.replace(/\\s+/g, '').startsWith('地区名默认保留（3项）')`), "地区名默认展开并标「地区名 默认保留（3 项）」");
  await clickText("收起", `[role="group"][aria-label="地区名"] button[data-group-toggle]`);
  await waitFor(`${regionGroup}.querySelectorAll('[data-row]').length === 0`, "收起地区名");
  await clickText("展开", `[role="group"][aria-label="地区名"] button[data-group-toggle]`);
  await waitFor(`${regionGroup}.querySelectorAll('[data-row]').length === 3`, "展开地区名");
  assert(await js(`${row("星棠市")}.textContent.includes('保留原文') && !${rowCheckbox("星棠市")}.checked`), "未勾选地区应保留原文");
  await js(`${regionSwitch("全选")}.click()`);
  await confirmRegions();
  await waitFor(`!!${regionSwitch("取消全选")}`, "切换为取消全选");
  assert(await js(`["星棠市","云岫区","合成市"].every(w => ${ROWS}.find(r => r.getAttribute('aria-label').startsWith(w + "，")).querySelector('input').checked)`), "全选未全部勾选");
  assert((await planEdits()).some((r) => r.action === "toggle_regions" && r.selected === true), "全选应落成计划编辑");
  assert(await js(`${row("星棠市")}.textContent.includes('[地区A]') && ${row("合成市")}.textContent.includes('机构名里仍有')`), "勾选后应显示预览代号与机构内残留提示");
  await decide("星屿", false);
  await settled();
  await clickText("一键导出");
  await waitFor(`!!document.querySelector('[aria-label="残留明细"] li')`, "残留按代号拦下");
  assert(await js(`document.querySelectorAll('[aria-label="残留明细"] > li').length === 1 && document.querySelector('[aria-label="残留明细"]').textContent.includes('[地区C]')`), "应按代号聚合");
  await clickText("返回摘要", '[role="dialog"] button');
  await js(`${rowCheckbox("合成市金融监管局")}.click()`);
  await js(`${rowCheckbox("合成市中级人民法院")}.click()`);
  await waitFor(`!${row("合成市")}.textContent.includes('机构名里仍有')`, "残留提示随勾选消失");
  await settled();
  await clickText("一键导出");
  await waitFor(text("已导出 2 份"), "导出完成");
  await open("");
  await drop(["/Users/demo/Desktop/合成股权转让协议.docx"]);
  await waitFor(`!!${regionSwitch("全选")}`, "新摘要");
  await js(`${regionSwitch("全选")}.click()`);
  await confirmRegions(true);
  await waitFor(`!!${regionSwitch("取消全选")}`, "已全选替换");
  assert(await js(`${rowCheckbox("合成市金融监管局")}.checked && ${rowCheckbox("合成市中级人民法院")}.checked`), "确认联动应同时勾选公共机构");
  await js(`${regionSwitch("取消全选")}.click()`);
  await waitFor(`!!${regionSwitch("全选")}`, "已恢复保留");
  await settled();
  assert(await js(`!${rowCheckbox("合成市金融监管局")}.checked && !${rowCheckbox("合成市中级人民法院")}.checked`), "取消全选应撤回联动");
  await decide("星屿", false);
  await settled();
  await clickText("一键导出");
  await waitFor(text("已导出 1 份"), "导出完成");
  const last = (await planEdits()).filter((r) => r.action === "toggle_regions").slice(-2).map((r) => r.selected);
  assert(JSON.stringify(last) === "[true,false]", "取消全选应落成计划编辑");
});

await flow("设置「默认替换地区名」：开关写入后端，新扫描地区默认勾选，逐条取消落成计划编辑，全文按计划高亮", async () => {
  await open("");
  await js(`document.querySelector('button[aria-label="设置与帮助"]').click()`);
  await waitFor(`!!document.querySelector('input[name="maskRegionsByDefault"]')`, "设置");
  assert(await js(`document.querySelector('input[name="maskRegionsByDefault"]').parentElement.querySelector('button[aria-label]').getAttribute('aria-label').includes('城投债')`), "说明应收进 ⓘ");
  assert(await js(`!document.querySelector('input[name="maskRegionsByDefault"]').checked`), "默认应关闭");
  await js(`document.querySelector('input[name="maskRegionsByDefault"]').click()`);
  await waitFor(text("已开启默认替换地区名，下次识别时生效。"), "开启提示");
  assert((await calls("app_update_settings")).some((r) => r.maskRegionsByDefault === true), "开关未写入后端");
  await js(`document.querySelector('button[aria-label="关闭（Esc）"]').click()`);
  await drop(["/Users/demo/Desktop/合成股权转让协议.docx"]);
  await waitFor(`!!${regionSwitch("取消全选")}`, "默认替换后的摘要");
  await waitFor(`${regionGroup}.querySelectorAll('[data-row]').length === 3`, "地区分组默认展开");
  await js(`${rowCheckbox("合成市")}.click()`);
  await waitFor(`!!${regionSwitch("全选")}`, "部分保留时可再次全选");
  await clickText("全文补漏");
  await waitFor(`!!document.querySelector('[data-fulltext-body] [data-text]')`, "全文");
  const [view] = (await calls("quick_get_scan_document")).slice(-1);
  assert(view.overlay === undefined, `全文应以计划为准，不再叠加前端选择：${JSON.stringify(view.overlay)}`);
  await waitFor(`[...document.querySelectorAll('[data-text="5"] span[title]')].some(e => e.textContent === "合成市" && e.title === "已取消替换（保留原文）")`, "全文高亮跟随计划");
  await clickText("返回摘要");
  await decide("星屿", false);
  await settled();
  await clickText("一键导出");
  await waitFor(text("已导出 1 份"), "导出完成");
  await js(`document.querySelector('button[aria-label="设置与帮助"]').click()`);
  await waitFor(`!!document.querySelector('input[name="maskRegionsByDefault"]')`, "设置");
  await js(`document.querySelector('input[name="maskRegionsByDefault"]').click()`);
  await waitFor(text("已改为默认保留地区名，下次识别时生效。"), "关闭提示");
});

await flow("全文划词补录「地区」（极速）：自动预选地区类别，补录后进入地区名分组并落成计划补录", async () => {
  await open("");
  await drop(["/Users/demo/Desktop/合成股权转让协议.docx"]);
  await waitFor(`!!${regionGroup}`, "摘要");
  await clickText("全文补漏");
  await waitFor(`!!document.querySelector('[data-fulltext-body] [data-text]')`, "全文");
  await selectIn(5, "青梧县");
  await waitFor(text("补录“青梧县”为："), "划词补录条");
  assert(await js(`document.querySelector('select[aria-label="补录类别"]').value === "Region" && [...document.querySelectorAll('select[aria-label="补录类别"] option')].some(o => o.textContent === "地区")`), "补录类别应含并预选「地区」");
  await clickText("加入替换");
  await waitFor(text("已补录“青梧县”（地区）"), "补录吐司");
  assert((await planEdits()).some((r) => r.action === "add_term" && r.original === "青梧县" && r.kind === "Region"), "补录地区应落成计划补录");
  await clickText("返回摘要");
  await waitFor(`!!${row("青梧县")} && ${regionGroup}.contains(${row("青梧县")})`, "补录地区进入地区名分组");
  await decide("星屿", false);
  await settled();
  await clickText("一键导出");
  await waitFor(text("已导出 1 份"), "导出完成");
});

await flow("地区名（项目）：全选与逐条取消落成计划编辑，划词补录地区只进本批计划", async () => {
  await unlockProject("project=1");
  await drop(["/Users/demo/Desktop/合成股权转让协议.docx"]);
  await waitFor(`!!${regionGroup}`, "项目摘要地区分组");
  await js(`${regionSwitch("全选")}.click()`);
  await confirmRegions();
  await waitFor(`!!${regionSwitch("取消全选")}`, "已全选替换");
  await js(`${rowCheckbox("合成市")}.click()`);
  await key("f", CTRL | 8, "KeyF", 70);
  await waitFor(`!!document.querySelector('[data-fulltext-body] [data-text]')`, "全文");
  await selectIn(5, "青梧县");
  await waitFor(text("补录“青梧县”为："), "划词");
  await clickText("加入替换");
  await waitFor(text("已补录“青梧县”（地区）"), "补录地区");
  assert(!(await calls("entity_add")).length, "补录地区不应提前写入项目");
  await key("f", CTRL | 8, "KeyF", 70);
  await waitFor(`!!${row("青梧县")} && ${rowCheckbox("青梧县")}.checked && ${regionGroup}.contains(${row("青梧县")})`, "补录地区本批勾选");
  await decide("星屿", true);
  await settled();
  await clickText("一键导出");
  await waitFor("window.__mockCalls.some(c => c.cmd === 'doc_export_masked')", "项目导出");
  const edits = (await planEdits()).map((r) => `${r.action}:${r.original ?? ""}:${r.selected ?? ""}`);
  assert(edits.includes("toggle_regions::true") && edits.includes("toggle:合成市:false") && edits.includes("add_term:青梧县:"), `项目地区编辑不对：${edits}`);
});

// ---------- 短简称顶部待办条、改词自动合并、比率 / 定量 / 表格选列、精简样例与分页；数值控制移到底栏；
// 表格选列专属抽屉、定量联动、输出到移到右侧 ----------
const MAIN = `[id="main"] > div:not([hidden]) `;
// 金额 · 比率 · 其他定量数据三个同款「名称 + 总处数 + 下拉」与「表格明细」在底栏左侧（data-numeric-controls 是 display: contents 的分组）。
const NUMCTL = `${FOOT}.querySelector('[data-numeric-controls]')`;
const numSel = (code) => `${FOOT}.querySelector('[data-numeric="${code}"] select')`;
/** 当前显示的字样（含「部分遮罩」等部分态）。 */
const shown = (code) => js(`(() => { const s = ${numSel(code)}; return s.options[s.selectedIndex].text; })()`);
async function pick(code, value) {
  await js(`(() => { const sel = ${numSel(code)}; Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value').set.call(sel, ${JSON.stringify(value)}); sel.dispatchEvent(new Event('change', { bubbles: true })); return true; })()`);
  await sleep(40);
}
const colsBtn = `${FOOT}.querySelector('[data-numeric-columns-open]')`;
const TOTAL = `document.querySelector('${'[id="main"] > div:not([hidden]) '}[data-total]')`;
const dataY = () => js(`+${TOTAL}.querySelector('[data-total-data]').innerText`);
const termX = () => js(`+${TOTAL}.querySelector('[data-total-terms]').innerText`);
const lastExport = () => js(`window.__lastExportRequest`);
const toasts = () => js(`document.body.innerText`);

await flow("短简称顶部待办条：点名并锁导出，「定位」清筛选平滑滚到并聚焦高亮该行，「全保留」「全替换」落成计划编辑", async () => {
  await open("");
  await drop(["/Users/demo/Desktop/合成股权转让协议.docx"]);
  await waitFor(`!!document.querySelector('${MAIN}section[aria-label="脱敏摘要"] [data-row]')`, "摘要");
  assert(await js(shortLocked("星屿")), "顶部应点名“星屿”并锁住导出，底栏不提短简称");
  const bar = await js(`${SHORT_BAR}.innerText`);
  for (const b of ["定位", "全替换", "全保留"]) assert(bar.includes(b), `待办条缺少「${b}」`);
  await setInput(`${MAIN}input[aria-label="筛选词条"]`, "王总");
  await waitFor(`!${rowOf("星屿")}`, "筛选后待确认行被隐藏");
  await js(`[...${SHORT_BAR}.querySelectorAll('button')].find(b => b.innerText === '定位').click()`);
  await waitFor(`document.querySelector('${MAIN}input[aria-label="筛选词条"]').value === '' && document.activeElement === ${rowOf("星屿")}`, "定位后清筛选并聚焦该行");
  assert(await js(`${rowOf("星屿")}.classList.contains('vd-flash')`), "定位后应短暂高亮该行");
  await js(`[...${SHORT_BAR}.querySelectorAll('button')].find(b => b.innerText === '全保留').click()`);
  await settled();
  assert(await js(`!${SHORT_BAR}`), "全保留后待办条应消失");
  assert(await js(`![...${FOOT}.querySelectorAll('button')].find(b => b.innerText.includes('一键导出')).disabled`), "处理完应解锁导出");
  const edits = (await planEdits()).map((r) => `${r.action}:${r.original}:${r.selected}`);
  assert(edits.includes("toggle:星屿:false"), `全保留应落成不替换：${edits}`);

  await unlockProject("project=1");
  await drop(["/Users/demo/Desktop/合成股权转让协议.docx"]);
  await waitFor(`!!document.querySelector('${MAIN}section[aria-label="脱敏摘要"] [data-row]')`, "项目摘要");
  assert(await js(shortLocked("星屿")), "项目模式同样只在顶部点名");
  await js(`[...${SHORT_BAR}.querySelectorAll('button')].find(b => b.innerText === '全替换').click()`);
  await settled();
  assert(await js(`!${SHORT_BAR} && ${rowCheckbox("星屿")}.checked`), "全替换后应勾选替换并收起待办条");
  const last = (await planEdits()).slice(-1)[0];
  assert(last.action === "toggle" && last.original === "星屿" && last.selected === true, "全替换应落成确认替换");
});

await flow("改词命中已有全称自动合并：轻提示、误抓词消失、抽屉与焦点切到目标词条并刷新代号（双模式）", async () => {
  await open("merge=1");
  await drop(["/Users/demo/Desktop/合成股权转让协议.docx"]);
  await waitFor(`!!${rowOf("范围以云杉零号合成科技有限公司")}`, "误抓词");
  await js(`${rowOf("范围以云杉零号合成科技有限公司")}.querySelector('button[aria-label^="看原文"]').click()`);
  await waitFor(`!!document.querySelector('${drawer}')`, "抽屉");
  await editTerm("范围以云杉零号合成科技有限公司", "云杉零号合成科技有限公司", "Company", true);
  await waitFor(text("已取消误抓词，并合并到已有词条“云杉零号合成科技有限公司”"), "合并轻提示");
  await settled();
  assert((await dialogs()) === 0 && !(await js(text("词条已有归属"))), "合并不应报错或弹窗");
  assert(await js(`!${rowOf("范围以云杉零号合成科技有限公司")}`), "误抓词应从摘要消失");
  await waitFor(`document.querySelector('${drawer} p[title]')?.title === '云杉零号合成科技有限公司'`, "抽屉切到目标词条");
  await waitFor(`${rowOf("云杉零号合成科技有限公司")}?.getAttribute('aria-current') === 'true' && document.activeElement === ${rowOf("云杉零号合成科技有限公司")}`, "焦点落到目标行");
  assert(await js(`${rowCheckbox("云杉零号合成科技有限公司")}.checked && ${rowOf("云杉零号合成科技有限公司")}.getAttribute('aria-label').includes('[公司B]')`), "目标应本批选中并保留原代号");

  await unlockProject("project=1&merge=1");
  await drop(["/Users/demo/Desktop/合成股权转让协议.docx"]);
  await waitFor(`!!${rowOf("范围以星屿零号示例公司")}`, "项目误抓词");
  await editTerm("范围以星屿零号示例公司", "星屿零号示例公司", "Company");
  await waitFor(text("已取消误抓词，并合并到已有词条“星屿零号示例公司”"), "项目合并轻提示");
  await waitFor(`!${rowOf("范围以星屿零号示例公司")} && document.querySelector('${drawer} p[title]')?.title === '星屿零号示例公司'`, "项目抽屉切到目标");
  const req = (await planEdits()).slice(-1)[0];
  assert(req.action === "rename_full" && req.original === "星屿零号示例公司", "改词仍走 rename_full");
});

await flow("数值：零命中项隐藏；三类同款「名称 + 总处数 + 下拉」；三类表格列默认全选可逐列勾，开关与选列随导出传入", async () => {
  await open("");
  await drop(["/Users/demo/Desktop/合成股权转让协议.docx"]);
  await waitFor(`!!document.querySelector('${MAIN}section[aria-label="脱敏摘要"] [data-row]')`, "摘要");
  assert(await js(`[...${FOOT}.querySelectorAll('[data-numeric]')].map(x => x.dataset.numeric).join() === 'amount' && !${colsBtn} && !document.querySelector('[data-numeric-strip]')`), "只有金额命中时只显示金额，比率与其他定量数据隐藏");
  await decide("星屿", false);
  await clickText("一键导出");
  await waitFor(text("已导出"), "导出");
  let req = await lastExport();
  assert(req.ratioMode === "Pass" && req.quantityMode === "Pass" && req.amountMode === "Mask", "默认金额遮罩、比率与其他定量数据保留");

  await open("num=1");
  await drop(["/Users/demo/Desktop/合成募集说明书.docx", "/Users/demo/Desktop/合成估值表.xlsx"]);
  await waitFor(`!!${NUMCTL}`, "底栏数值控件");
  const strip = await js(`[...${FOOT}.querySelectorAll('[data-bar-controls] [data-numeric], [data-bar-controls] [data-numeric-columns-open]')].map(x => x.dataset.numeric !== undefined ? x.querySelector('label').innerText + x.querySelector('b').innerText + x.querySelector('select').selectedOptions[0].text : x.getAttribute('aria-label')).join('|')`);
  assert(strip === "金额46遮罩|比率18保留|其他定量数据27保留|表格明细", `底栏三类数值不对：${strip}`);
  assert(!/（弱）/.test(await js(`[...${numSel("amount")}.options].map(o => o.text).join()`)) && (await js(`[...${numSel("amount")}.options].map(o => o.text).join('|')`)) === "遮罩|随机等比缩放|保留", "金额选项应为遮罩 / 随机等比缩放 / 保留");
  assert((await js(`[...${numSel("quantity")}.options].map(o => o.text).join('|')`)) === "保留|遮罩", "其他定量数据选项应为保留 / 遮罩");
  assert(/正文 \d+ 处 · 表格 \d+ 处/.test(await js(`${FOOT}.querySelector('[data-numeric="quantity"]').title`)), "悬停应拆分正文 / 表格");
  await pick("ratio", "Mask");
  await js(`${colsBtn}.click()`);
  await waitFor(`!!document.querySelector('footer [data-numeric-columns]')`, "表格明细");
  const COLS = `[...document.querySelectorAll('footer[data-gate="actionbar"] [data-numeric-columns]')].find(e => e.offsetParent)`;
  const box = (table, ref, kind) => `${COLS}.querySelector('[data-table="${table}"] [data-kind="${kind}"] label[title^="${ref} 列"] input')`;
  assert(await js(`${box("word/document.xml#1", "B", "amount")}.checked && ${box("word/document.xml#1", "C", "ratio")}.checked && !${box("word/document.xml#1", "C", "ratio")}.disabled && ${box("word/document.xml#1", "D", "quantity")}.checked`), "三类表格列默认全选且都可勾");
  assert(await js(`!${COLS}.innerText.includes(":Quantity") && ${COLS}.querySelector('[data-table="word/document.xml#2"] label[title^="B 列 · 员工人数"] input').checked`), "混合列只显示原列号，默认勾选");
  assert(await js(`![...${COLS}.querySelectorAll('button')].some(b => /定量全选|取消定量/.test(b.innerText))`), "抽屉右上角不再有「定量全选 / 取消定量」");
  await js(`${box("word/document.xml#1", "D", "quantity")}.click()`);
  await js(`${box("利润表", "F", "quantity")}.click()`);
  await js(`${box("利润表", "E", "ratio")}.click()`);
  await waitFor(`${FOOT}.querySelector('[data-numeric="ratio"]').dataset.state === 'partial'`, "比率部分遮罩");
  assert((await shown("ratio")) === "部分遮罩" && (await shown("quantity")) === "保留", "比率开着取消部分列回显「部分遮罩」，其他定量数据保留时不回显部分态");
  await decide("星屿", true);
  await clickText("一键导出");
  await waitFor(text("已导出"), "导出");
  req = await lastExport();
  const word = req.filePolicies.find((p) => p.fileId === "f0");
  const excel = req.filePolicies.find((p) => p.fileId === "f1");
  assert(req.ratioMode === "Mask" && req.quantityMode === "Pass", "比率遮罩、其他定量数据保留应随导出传入（部分态不改请求枚举）");
  assert(JSON.stringify(word.selectedWordColumns) === JSON.stringify({ "word/document.xml#1": ["B", "C"], "word/document.xml#2": ["B", "C", "B:Quantity", "E"], "word/header1.xml#1": ["B"] }), `Word 选列应列出本文件全部表：${JSON.stringify(word.selectedWordColumns)}`);
  assert(JSON.stringify(excel.selectedExcelColumns) === JSON.stringify({ 利润表: ["C", "D"] }), `Excel 选列不对：${JSON.stringify(excel.selectedExcelColumns)}`);
});

await flow("部分态：重选「遮罩」恢复该类全表列；「保留」即全局保留且勾选不丢，重开复用；设置默认遮罩比率后新批次初值为遮罩（项目）", async () => {
  await unlockProject("project=1&num=1");
  await js(`document.querySelector('button[aria-label="设置与帮助"]').click()`);
  await waitFor(`!!document.querySelector('#setting-ratioMode')`, "设置开关");
  await js(`document.querySelector('#setting-ratioMode').click()`);
  await waitFor(`window.__mock.settings.ratioMode === 'Mask'`, "设置已保存");
  await key("Escape", 0, "Escape", 27);
  await drop(["/Users/demo/Desktop/合成募集说明书.docx"]);
  await waitFor(`!!${NUMCTL}`, "项目底栏数值控件");
  assert((await js(`${numSel("ratio")}.value`)) === "Mask", "新批次比率初值应取设置");
  await pick("quantity", "Mask");
  const SUMMARY = `${FOOT}.querySelector('[data-numeric-columns-summary]').innerText`;
  await js(`${colsBtn}.click()`);
  await waitFor(`/其他定量数据 (\\d+)\\/\\1 列/.test(${SUMMARY})`, "其他定量数据列默认全选");
  const y0 = await dataY();
  await js(`${FOOT}.querySelector('[data-drawer="columns"] [data-kind="quantity"] input').click()`);
  await waitFor(`${FOOT}.querySelector('[data-numeric="quantity"]').dataset.state === 'partial'`, "部分遮罩");
  assert((await shown("quantity")) === "部分遮罩", "取消部分列后回显「部分遮罩」");
  assert((await dataY()) === y0 - 6, `顶栏数据处数应实时扣除取消列：${y0} → ${await dataY()}`);
  await pick("quantity", "Pass");
  await waitFor(`${numSel("quantity")}.value === 'Pass'`, "保留");
  assert(!/其他定量数据 (\d+)\/\1 列/.test(await js(SUMMARY)), "保留时勾选不丢");
  await pick("quantity", "Mask");
  assert((await shown("quantity")) === "部分遮罩", "从保留重开复用原勾选");
  await pick("quantity", "Mask");
  await waitFor(`/其他定量数据 (\\d+)\\/\\1 列/.test(${SUMMARY}) && ${FOOT}.querySelector('[data-numeric="quantity"]').dataset.state === 'on'`, "重选遮罩恢复全表列");
  assert((await dataY()) === y0, "恢复后数据处数回到全量");
  await decide("星屿", true);
  await settled();
  await clickText("一键导出");
  await waitFor("!!window.__lastExportRequest", "项目导出");
  const req = await lastExport();
  assert(req.ratioMode === "Mask" && req.quantityMode === "Mask", "项目导出应带比率与其他定量数据遮罩");
  assert(JSON.stringify(req.filePolicies[0].selectedWordColumns) === JSON.stringify({ "word/document.xml#1": ["B", "C", "D"], "word/document.xml#2": ["B", "C", "B:Quantity", "E"], "word/header1.xml#1": ["B"] }), `重选遮罩应勾齐：${JSON.stringify(req.filePolicies[0].selectedWordColumns)}`);
});

await flow("极速随机等比缩放：首次弹确认并持久记住，导出逐次带 scaleRiskConfirmed；取消即维持原状", async () => {
  await open("num=1");
  await drop(["/Users/demo/Desktop/合成募集说明书.docx"]);
  await waitFor(`!!${NUMCTL}`, "底栏数值控件");
  await pick("amount", "Scale");
  await waitFor(`!!document.querySelector('[role="dialog"]')?.innerText.includes('开启「随机等比缩放」前请先了解安全边界')`, "首次确认弹窗");
  await clickText("改用遮罩", '[role="dialog"] button');
  await waitFor(`!document.querySelector('[role="dialog"]') && ${numSel("amount")}.value === 'Mask'`, "取消后维持遮罩");
  await pick("amount", "Scale");
  await waitFor(`!!document.querySelector('[role="dialog"]')`, "再次弹窗");
  await js(`document.querySelector('[role="dialog"] input[type="checkbox"]').click()`);
  await clickText("开启缩放", '[role="dialog"] button');
  await waitFor(`${numSel("amount")}.value === 'Scale'`, "已缩放");
  assert((await calls("app_update_settings")).some((r) => r.scaleWarningAcknowledged === true) && (await js(`window.__mock.settings.scaleWarningAcknowledged`)), "确认应持久记住到 quickSettings");
  assert((await shown("amount")) === "随机等比缩放", "下拉显示「随机等比缩放」");
  await decide("星屿", true);
  await settled();
  await clickText("一键导出");
  await waitFor(text("已导出"), "极速缩放导出");
  const req = await lastExport();
  assert(req.amountMode === "Scale" && req.scaleRiskConfirmed === true, `极速缩放导出须带 scaleRiskConfirmed：${JSON.stringify({ m: req.amountMode, c: req.scaleRiskConfirmed })}`);
  // 新批次：已记住，不再弹窗。
  await open("num=1");
  await js(`window.__mock.settings.scaleWarningAcknowledged = true`);
  await drop(["/Users/demo/Desktop/合成募集说明书.docx"]);
  await waitFor(`!!${NUMCTL}`, "新批次");
  await pick("amount", "Scale");
  await sleep(200);
  assert((await dialogs()) === 0 && (await js(`${numSel("amount")}.value`)) === "Scale", "已确认过不再弹窗");
});

await flow("顶栏「将替换 X 处敏感词 · Y 处数据」随勾选、开关与表格列实时变化", async () => {
  await open("num=1");
  await drop(["/Users/demo/Desktop/合成募集说明书.docx", "/Users/demo/Desktop/合成估值表.xlsx"]);
  await waitFor(`!!${TOTAL}?.querySelector('[data-total-data]')`, "顶栏加总");
  assert(/^将替换\s*\d+\s*处敏感词\s*·\s*\d+\s*处数据$/.test((await js(`${TOTAL}.innerText`)).trim()), "顶栏口径");
  const x0 = await termX();
  const n = await js(`+${rowOf("星屿零号示例公司")}.getAttribute('aria-label').match(/×(\\d+)/)[1]`);
  await js(`${rowCheckbox("星屿零号示例公司")}.click()`);
  await waitFor(`+${TOTAL}.querySelector('[data-total-terms]').innerText === ${x0 - n}`, "取消词条后 X 扣掉其出现次数");
  const y0 = await dataY();
  await pick("ratio", "Mask");
  assert((await dataY()) === y0 + 18, "比率遮罩后 Y 加上比率处数");
  await pick("amount", "Pass");
  assert((await dataY()) === y0 + 18 - 46 + (await js(`+${FOOT}.querySelector('[data-numeric="amount"]').title.match(/公开基准 (\\d+) 处/)[1]`)), "金额保留后只计强制锚点");
  assert(/去重/.test(await js(`${TOTAL}.title`)) && /金额 \d+ · 比率 18 · 其他定量数据 0/.test(await js(`${TOTAL}.title`)), "悬停给去重词条数与三类分项");
});

await flow("摘要分组：全部同款头可收起 / 展开，仅低置信默认收起；筛选与「定位」自动展开命中分组", async () => {
  await open("ai=1");
  await drop(["/Users/demo/Desktop/合成股权转让协议.docx"]);
  await waitFor(`!!document.querySelector('${MAIN}[role="group"][data-group="low"]')`, "低置信分组");
  const state = () => js(`[...document.querySelectorAll('${MAIN}[role="group"][data-group]')].map(g => g.dataset.group + ':' + g.querySelector('[data-group-toggle]').innerText.trim()).join()`);
  const st = await state();
  assert(/low:展开/.test(st) && !/(company|person|public|region):展开/.test(st), `默认只收起低置信：${st}`);
  const company = `document.querySelector('${MAIN}[role="group"][data-group="company"]')`;
  await js(`${company}.querySelector('[data-group-toggle]').click()`);
  await waitFor(`!${company}.querySelector('[data-row]')`, "收起公司与机构");
  // 顶部「定位」：自动展开待确认短简称所在分组。
  await js(`[...${SHORT_BAR}.querySelectorAll('button')].find(b => b.innerText === '定位').click()`);
  await waitFor(`!!${company}.querySelector('[data-row]') && document.activeElement === ${rowOf("星屿")}`, "定位自动展开命中分组");
  await js(`${company}.querySelector('[data-group-toggle]').click()`);
  await waitFor(`!${company}.querySelector('[data-row]')`, "再次收起");
  await setInput(`${MAIN}input[aria-label="筛选词条"]`, "云杉");
  await waitFor(`!!${company}.querySelector('[data-row]')`, "筛选自动展开命中分组");
  await setInput(`${MAIN}input[aria-label="筛选词条"]`, "");
  await js(`document.querySelector('${MAIN}[role="group"][data-group="low"] [data-group-toggle]').click()`);
  await waitFor(`!!document.querySelector('${MAIN}[role="group"][data-group="low"] [data-row]')`, "展开低置信");
});

await flow("开比率遇到替换区间不一致：只给「知道了」，不再引去风险面板；改回保留即可导出（双模式）", async () => {
  for (const [query, project] of [["num=1&overlap=1", false], ["project=1&num=1&overlap=1", true]]) {
    if (project) await unlockProject(query);
    else await open(query);
    await drop(["/Users/demo/Desktop/合成募集说明书.docx"]);
    await waitFor(`!!${NUMCTL}`, "底栏数值开关");
    await pick("ratio", "Mask");
    await decide("星屿", true);
    await settled();
    await clickText("一键导出");
    await waitFor(text("替换区间不一致"), "重叠报错");
    const bar = `document.querySelector('[data-error-action]')`;
    assert(await js(`${bar}.dataset.errorAction === 'dismiss'`), "Overlap 应映射为「知道了」");
    const labels = await js(`[...${bar}.querySelectorAll('button')].map(b => b.innerText.trim())`);
    assert(!labels.includes("去处理") && labels.includes("知道了"), `报错条按钮不对：${labels}`);
    assert(await js(`${bar}.innerText.includes('核对原件并另存，或排除此文件')`), "应原样显示后端说明");
    await js(`[...${bar}.querySelectorAll('button')].find(b => b.innerText.trim() === '知道了').click()`);
    await waitFor(`!document.querySelector('[data-error-action]')`, "报错条收起");
    await pick("ratio", "Pass");
    await clickText("一键导出");
    await waitFor(project ? "window.__lastExportRequest?.ratioMode === 'Pass' && window.__mockCalls.some(c => c.cmd === 'doc_export_masked')" : text("已导出"), "改回保留后导出");
  }
});

await flow("极速输出目录：默认自定义路径可切回原文件夹，本次选择不改偏好", async () => {
  for (const useSource of [false, true]) {
    await open("");
    await js(`Object.assign(window.__mock.settings, { defaultOutputMode: "CustomDir", customOutputDir: "/Users/demo/Desktop/外发" })`);
    await drop(["/Users/demo/Downloads/合成股权转让协议.docx"]);
    const select = `${FOOT}?.querySelector('[data-bar-output] select')`;
    await waitFor(`${select}?.value === "custom"`, "下拉初始使用偏好中的目录");
    if (useSource) {
      await js(`(() => { const el = ${select}; el.value = "source"; el.dispatchEvent(new Event("change", { bubbles: true })); })()`);
      await waitFor(`${select}?.value === "source"`, "切回原文件夹");
    }
    await decide("星屿", false);
    await clickText("一键导出");
    await waitFor(text("已导出"), "极速导出");
    assert((await lastExport()).outputDir === (useSource ? undefined : "/Users/demo/Desktop/外发"), "导出必须按下拉当前值发送 outputDir");
    assert(await js(`window.__mock.settings.defaultOutputMode === "CustomDir" && window.__mock.settings.customOutputDir === "/Users/demo/Desktop/外发"`), "单次选择不应改写默认目录");
  }
});

await flow("底栏：「表格明细」切换专属抽屉（与风险抽屉互斥、点开即见勾选框）；其他定量数据部分态与重选恢复；输出到紧挨一键导出（双模式）", async () => {
  const DRAWERS = `[...${FOOT}.querySelectorAll('[data-drawer]')].map(d => d.dataset.drawer).join()`;
  const SUMMARY = `${FOOT}.querySelector('[data-numeric-columns-summary]').innerText`;
  for (const [query, project] of [["num=1&many=1", false], ["project=1&num=1&many=1", true]]) {
    if (project) await unlockProject(query);
    else await open(query);
    await drop(["/Users/demo/Desktop/合成募集说明书.docx", "/Users/demo/Desktop/合成估值表.xlsx"]);
    await waitFor(`!!${colsBtn}`, "表格明细");
    assert((await js(`${colsBtn}.title`)) === "按表格明细勾选", "悬停提示「按表格明细勾选」");
    assert((await js(DRAWERS)) === "", "默认不展开任何抽屉");
    assert(await js(`(() => { const out = ${FOOT}.querySelector('[data-bar-output]'); const last = [...out.children].at(-1); return last.innerText.includes('原文件夹') && out.nextElementSibling.querySelector('button').innerText.includes('一键导出') && !${FOOT}.querySelector('[data-bar-controls]').innerText.includes('原文件夹'); })()`), "输出到应在右侧紧挨一键导出，左侧只放数值");
    // 点一次立即展开专属面板，直接看到每张表的勾选框；风险面板不混入。
    await js(`${colsBtn}.click()`);
    await waitFor(`${DRAWERS} === 'columns'`, "点一次即展开表格数值列");
    assert(await js(`${colsBtn}.getAttribute('aria-expanded') === 'true'`), "表格明细应显示展开态");
    assert(await js(`${FOOT}.querySelectorAll('[data-drawer="columns"] [data-table] input[type="checkbox"]').length > 40 && !${FOOT}.querySelector('[data-drawer="columns"] [data-risk-panel]')`), "点开即直接列出每张表的勾选框，且不混入风险面板");
    assert(/^\d+ 张表 · 金额 \d+\/\d+ 列 · 比率 \d+\/\d+ 列 · 其他定量数据 \d+\/\d+ 列$/.test((await js(SUMMARY)).trim()), `汇总行不对：${await js(SUMMARY)}`);
    // 风险条与表格明细互斥。
    await js(`${FOOT}.querySelector(':scope > button[aria-expanded]').click()`);
    await waitFor(`${DRAWERS} === 'risk'`, "点风险条只开风险抽屉并关掉表格数值列");
    assert(await js(`${colsBtn}.getAttribute('aria-expanded') === 'false' && !!${FOOT}.querySelector('[data-drawer="risk"] [data-risk-panel]') && !${FOOT}.querySelector('[data-drawer="risk"] [data-numeric-columns]')`), "风险抽屉只放文件级风险");
    await js(`${colsBtn}.click()`);
    await waitFor(`${DRAWERS} === 'columns'`, "点表格明细关掉风险抽屉");
    await js(`${colsBtn}.click()`);
    await waitFor(`${DRAWERS} === ''`, "再点一次收起");
    await js(`${colsBtn}.click()`);
    await waitFor(`${DRAWERS} === 'columns'`, "再次展开");
    await js(`${FOOT}.querySelector('[data-numeric-columns-close]').click()`);
    await waitFor(`${DRAWERS} === ''`, "面板内「收起」");
    // 其他定量数据：遮罩 = 正文 + 全部勾选列；取消一列回显部分遮罩；重选遮罩恢复全表列。
    await js(`${colsBtn}.click()`);
    await waitFor(`${DRAWERS} === 'columns'`, "展开表格明细");
    await pick("quantity", "Mask");
    await waitFor(`/其他定量数据 (\\d+)\\/\\1 列/.test(${SUMMARY})`, "其他定量数据列默认全选");
    await js(`${FOOT}.querySelector('[data-drawer="columns"] [data-kind="quantity"] input').click()`);
    await waitFor(`!/其他定量数据 (\\d+)\\/\\1 列/.test(${SUMMARY}) && ${FOOT}.querySelector('[data-numeric="quantity"]').dataset.state === 'partial'`, "逐列微调回显部分遮罩");
    await pick("quantity", "Mask");
    await waitFor(`/其他定量数据 (\\d+)\\/\\1 列/.test(${SUMMARY})`, "重选遮罩恢复全表列");
    await decide("星屿", true);
    await js(`window.__lastExportRequest = null`);
    await clickText("一键导出");
    await waitFor(`window.__lastExportRequest?.quantityMode === 'Mask'`, "导出带定量遮罩");
    const req = await lastExport();
    const xl = req.filePolicies.find((p) => p.selectedExcelColumns);
    assert(xl && xl.selectedExcelColumns["利润表"].includes("F"), `表格其他定量数据列应一并遮罩：${JSON.stringify(xl?.selectedExcelColumns)}`);
  }
});

await flow("精简样例：频次用命中总数而非样例数，看原文按 offset 分页续取", async () => {
  await open("many=1");
  await drop(["/Users/demo/Desktop/合成股权转让协议.docx"]);
  await waitFor(`!!${rowOf("星屿")}`, "摘要");
  const plan = await js(`[...window.__mockPlans.values()].slice(-1)[0]`);
  assert(await js(`${rowOf("星屿")}.getAttribute('aria-label').includes('×6')`), "短简称应显示命中总数 6，而不是样例数 3");
  const dto = (await calls("quick_inspect_input")).length;
  assert(dto > 0 && plan, "缺少计划");
  await js(`${rowOf("星屿零号示例公司")}.querySelector('button[aria-label^="看原文"]').click()`);
  await waitFor(`!!document.querySelector('${drawer} [data-more]')`, "加载更多");
  const before = await js(`document.querySelectorAll('${drawer} ol > li[class*="border bg-white"]').length`);
  await js(`document.querySelector('${drawer} [data-more] button').click()`);
  await waitFor(`document.querySelectorAll('${drawer} ol > li[class*="border bg-white"]').length > ${before}`, "续取下一页");
  const ctxReq = (await calls("quick_get_context_samples")).slice(-1)[0];
  assert(before === 50 && ctxReq.offset === 50 && ctxReq.limit === 50, `分页请求不对：${before} ${JSON.stringify(ctxReq)}`);
});

// ---------- 三档本地识别、对比弹窗、低置信六类提示与全分组「全选 / 取消全选」 ----------
const SET = `document.querySelector('aside[aria-label="设置与帮助"]')`;
const card = (mode) => `document.querySelector('[data-recognition] [data-mode="${mode}"]')`;

await flow("识别方式三档：写 recognitionMode，加载中不改回仅用规则，就绪后顶栏同步激活档；8 GB 选增强只给行内轻提示；对比弹窗可开可关", async () => {
  await open("ai=1&mem=8");
  await js(`document.querySelector('button[aria-label="设置与帮助"]').click()`);
  await waitFor(`${card("localLite")}?.querySelector('input').checked`, "8 GB 默认选中本机推荐的轻量");
  assert(await js(`${card("localLite")}.innerText.includes('本机推荐') && !${card("localLarge")}.innerText.includes('本机推荐')`), "本机推荐应标在轻量");
  assert(await js(`!document.querySelector('[data-low-memory]')`), "选轻量不应有低内存提示");
  await js(`${card("localLarge")}.querySelector('input').click()`);
  await waitFor(`${card("localLarge")}.querySelector('input').checked && ${card("localLarge")}.innerText.includes('加载中')`, "增强加载中仍保持所选");
  assert(await js(`document.querySelector('[data-low-memory]').innerText.trim() === '精细识别额外占约 0.9 GB 内存，建议关闭大型软件使用'`) && (await dialogs()) === 0, "低内存只给行内轻提示，不弹窗");
  assert((await calls("app_update_settings")).slice(-1)[0].recognitionMode === "localLarge", "应写 recognitionMode");
  // 880 宽时状态点旁不显示短名，按状态点的数据与读屏文字核对。
  await waitFor(`document.querySelector('header [data-engine]').dataset.engine === 'localLarge' && document.querySelector('header [data-engine]').getAttribute('aria-label').includes('规则 + 精细识别模型')`, "就绪后顶栏显示精细识别");
  assert(await js(`!${card("localLarge")}.innerText.includes('加载中')`), "就绪后卡片去掉加载中");
  await js(`document.querySelector('[data-compare-open]').click()`);
  await waitFor(`!!document.querySelector('[role="dialog"] [data-compare-table]')`, "对比弹窗");
  assert(await js(`document.querySelector('[data-compare]').innerText.includes('以实测 Windows 办公本（四线程 CPU）为参考')`), "对比弹窗应注明 Windows 实测环境");
  assert(await js(`document.querySelector('[role="dialog"] [data-compare-table] thead th:nth-child(4)').className.includes('bg-seal')`), "当前所选档整列淡朱底");
  await key("Escape", 0, "Escape", 27);
  await waitFor(`!document.querySelector('[role="dialog"]')`, "Esc 关闭弹窗");
  assert(await js(`!!${SET}`), "关弹窗不应连带关闭设置抽屉");
  await js(`${card("ruleOnly")}.querySelector('input').click()`);
  await waitFor(text("纯规则：人名容易漏识"), "选纯规则后常驻提醒");
  await waitFor(`document.querySelector('header [data-engine]').getAttribute('aria-label').includes('纯规则')`, "顶栏显示纯规则");
});

await flow("缺模型：精细识别置灰「未安装」点不动；所选模型加载失败时卡片标「未生效」，顶栏转琥珀并说明回退", async () => {
  await open("lite=1&mode=localLite");
  await js(`document.querySelector('button[aria-label="设置与帮助"]').click()`);
  await waitFor(`!!${card("localLarge")}`, "卡片");
  assert(await js(`${card("localLarge")}.querySelector('input').disabled && ${card("localLarge")}.innerText.includes('未安装')`), "精细识别应置灰未安装");
  await js(`${card("localLarge")}.click()`);
  await sleep(150);
  assert(!(await calls("app_update_settings")).some((r) => r.recognitionMode === "localLarge"), "未安装的档不应写入");
  await waitFor(`${card("localLite")}.innerText.includes('未生效')`, "加载失败标未生效");
  assert(await js(`${card("localLite")}.querySelector('input').checked`), "失败后仍保持用户所选，不改回纯规则");
  assert(await js(`document.querySelector('header [data-engine] span').className.includes('amber') && document.querySelector('header [data-engine]').title.includes('已自动回退到纯规则')`), "顶栏应转琥珀并说明回退");
});

await flow("低置信六类提示：默认不勾、低置信「全选」逐个落成 toggle（不转手动词条）且留在核对区，「取消全选」全部退回；地区名「全选」不带上疑似公共机构", async () => {
  await open("ai=1&sixHints=1");
  await drop(["/Users/demo/Desktop/合成股权转让协议.docx"]);
  const low = `document.querySelector('${MAIN}[role="group"][data-group="low"]')`;
  await waitFor(`!!${low}`, "低置信分组");
  await js(`${low}.querySelector('[data-group-toggle]').click()`);
  await waitFor(`${low}.querySelectorAll('[data-row]').length >= 8`, "展开低置信");
  const words = ["幻星舟", "林岫川", "启明新能源科技", "墨川城投", "观澜路 88 号", "合成转债", "合成市财政局", "云杉科技"];
  assert(await js(`${JSON.stringify(words)}.every(w => !${ROWS}.find(r => r.getAttribute('aria-label').startsWith(w + "，")).querySelector('input').checked)`), "提示应默认不勾选");
  await clickText("疑似人名 2", '[aria-label="按类别筛选可疑词"] button');
  await waitFor(`${low}.querySelectorAll('[data-row]').length === 2`, "仅列两条人名提示");
  await js(`document.querySelector('[aria-label="按类别筛选可疑词"] button').click()`);
  await waitFor(`${low}.querySelectorAll('[data-row]').length >= 8`, "恢复所有类别");
  // 地区名「全选」只发一次 toggle_regions，疑似公共机构（含地区名「合成市」）保持不勾。
  const before = (await planEdits()).length;
  await clickText("全选", `${MAIN}button[data-select-all="region"]`);
  await confirmRegions();
  await waitFor(`${rowCheckbox("合成市")}?.checked`, "地区名全选");
  await settled();
  const regionEdits = (await planEdits()).slice(before);
  assert(regionEdits.length === 1 && regionEdits[0].action === "toggle_regions" && regionEdits[0].selected === true, `地区名全选应为一次 toggle_regions：${JSON.stringify(regionEdits)}`);
  assert(await js(`!${rowCheckbox("合成市财政局")}.checked`), "疑似公共机构不应随地区名勾选");
  // 低置信「全选」。
  const mark = (await planEdits()).length;
  await js(`${low}.querySelector('button[data-select-all="low"]').click()`);
  await settled();
  await waitFor(`${low}.querySelector('button[data-select-all="low"]').innerText.trim() === '取消全选'`, "低置信已全选");
  const edits = (await planEdits()).slice(mark);
  assert(edits.every((r) => r.action === "toggle" && r.selected === true) && edits.length >= words.length, `低置信全选应逐个 toggle：${JSON.stringify(edits.map((r) => r.action))}`);
  assert(!(await calls("mask_plan_update")).some((r) => r.action === "add_term"), "模型提示不应转成手动词条");
  assert(await js(`${JSON.stringify(words.filter((w) => w !== "云杉科技"))}.every(w => ${low}.contains(${ROWS}.find(r => r.getAttribute('aria-label').startsWith(w + "，"))))`), "勾选后的模型提示仍在低置信区");
  await js(`${low}.querySelector('button[data-select-all="low"]').click()`);
  await settled();
  await waitFor(`${low}.querySelector('button[data-select-all="low"]').innerText.trim() === '全选'`, "低置信取消全选");
  assert(await js(`[...${low}.querySelectorAll('[data-row] input')].every(i => !i.checked)`), "取消全选后低置信全部不勾");
});

await flow("分组头「全选 / 取消全选」：公司与机构取消全选时保留黑名单必替项；公共机构全选；两种模式同款", async () => {
  for (const [query, project] of [["block=1", false], ["project=1&block=1", true]]) {
    if (project) await unlockProject(query);
    else await open(query);
    await drop(["/Users/demo/Desktop/合成股权转让协议.docx"]);
    const company = `document.querySelector('${MAIN}[role="group"][data-group="company"]')`;
    await waitFor(`!!${company}?.querySelector('button[data-select-all]')`, "公司与机构分组头");
    const heads = await js(`[...document.querySelectorAll('${MAIN}[role="group"][data-group]')].map(g => g.dataset.group + ':' + [...g.querySelector('[data-group-head]').querySelectorAll('button')].map(b => b.innerText.trim()).join('/')).join(' ')`);
    assert(heads.split(" ").every((x) => /:(全选|取消全选)\/(展开|收起)$/.test(x)), `每个分组头都应有全选 + 展开收起：${heads}`);
    await decide("星屿", true);
    await waitFor(`${company}.querySelector('button[data-select-all]').innerText.trim() === '取消全选'`, "公司与机构已全选");
    await js(`${company}.querySelector('button[data-select-all]').click()`);
    await settled();
    await waitFor(`${company}.querySelector('button[data-select-all]').innerText.trim() === '全选'`, "取消全选");
    assert(await js(`${rowCheckbox("星屿零号示例公司")}.checked && ${rowCheckbox("星屿零号示例公司")}.disabled && !${rowCheckbox("云杉零号合成科技有限公司")}.checked`), "取消全选应保留必替项");
    const pub = `document.querySelector('${MAIN}[role="group"][data-group="public"]')`;
    await js(`${pub}.querySelector('button[data-select-all]').click()`);
    await settled();
    await waitFor(`[...${pub}.querySelectorAll('[data-row] input')].every(i => i.checked)`, "公共机构全选");
  }
});

// ---------- 文件夹批量、PPT/CSV、交接包、核对单与多类别可疑词 ----------
const dlg = (t) => `[...document.querySelectorAll('[role="dialog"] button')].find(b => b.textContent.trim() === ${JSON.stringify(t)})`;
const formatBox = (label) => `[...document.querySelectorAll('[role="dialog"] fieldset label')].find(l => l.textContent.startsWith(${JSON.stringify(label)}))?.querySelector('input')`;

await flow("文件夹（极速）：Ctrl+Shift+O 只读扫描 → 格式筛选与跳过原因 → 按原相对目录导出并可导出核对单", async () => {
  await open("");
  await waitFor(text("选择文件夹"), "首页三按钮");
  await key("O", CTRL | 8, "KeyO", 79);
  await waitFor(text("文件夹批量处理 · 2026尽调底稿"), "文件夹弹窗");
  assert(await js(text("极速模式暂不支持 PDF（共 1 份）")), "极速模式应提示 PDF 需切项目模式");
  assert(await js(text("跳过 5 份不支持或受限文件")), "跳过数应只计业务跳过项");
  await clickText("已跳过 5 份文件（点此查看原因）");
  await waitFor(text("快捷方式或链接文件（为防越权读取已跳过）"), "跳过原因");
  assert(await js(text("系统临时或隐藏文件（已自动忽略 3 项）")), "系统临时文件应合并计数");
  await js(`${formatBox("纯文本")}.click()`);
  await waitFor(`!!${dlg("扫描 5 份")}`, "筛选后计数");
  await js(`${dlg("扫描 5 份")}.click()`);
  await waitFor(`!!document.querySelector('section[aria-label="脱敏摘要"] [data-row]')`, "摘要");
  const [inspect] = (await calls("quick_inspect_input")).slice(-1);
  assert(inspect.source.folderRoot === "/Users/demo/Desktop/2026尽调底稿" && inspect.source.paths.length === 5 && !inspect.source.paths.some((p) => /\.(txt|md|pdf)$/.test(p)), `扫描请求不对：${JSON.stringify(inspect.source)}`);
  assert(await js(`document.querySelector('aside[aria-label="文件列表"]').innerText.includes("01-主协议/")`), "文件栏应显示相对子目录");
  assert(await js(`[...document.querySelectorAll('footer[data-gate="actionbar"] select option')].some(o => o.selected && o.textContent === "原目录旁新建文件夹")`), "输出默认应为原目录旁新建文件夹");
  await decide("星屿", false);
  await settled();
  await clickText("一键导出");
  await waitFor(text("已导出 5 份"), "导出完成");
  const [req] = (await calls("quick_export_masked")).slice(-1);
  assert(req.preserveDirectoryStructure === true && req.outputDir === undefined, "应按原目录导出到新根目录");
  assert(await js(text("已按原文件夹层级输出到：/Users/demo/Desktop/2026尽调底稿_脱敏")) && (await js(text("01-主协议/"))) && (await js(text("· 已保留原文字编码与分列格式"))) && (await js(text("· 演讲者备注与版式已保留"))), "完成页缺少输出根目录、相对路径或格式说明");
  await js(`document.querySelector('[data-gate="actionbar"] [aria-label="更多"]').click()`);
  await clickText("导出核对单");
  await waitFor(text("导出脱敏处理核对单"), "核对单弹窗");
  assert(await js(text("/Users/demo/Desktop/2026尽调底稿_脱敏")), "核对单默认保存到本次输出目录");
  await js(`document.querySelectorAll('[role="dialog"] input[name="audit-format"]')[1].click()`);
  await js(`${dlg("导出核对单")}.click()`);
  await waitFor(text("经复查不含任何敏感原文"), "核对单完成");
  const [audit] = (await calls("quick_export_audit_report")).slice(-1);
  assert(audit.format === "Text" && audit.outputDir === "/Users/demo/Desktop/2026尽调底稿_脱敏" && audit.autoSuffixOnExists === true, `核对单请求不对：${JSON.stringify(audit)}`);
});

await flow("文件夹：空文件夹展开跳过原因并只给「重选文件夹」；超出单批上限时禁止开始", async () => {
  await open("");
  await js(`window.__mockFolder = "/Users/demo/Desktop/空文件夹"`);
  await clickText("选择文件夹");
  await waitFor(text("所选文件夹中没有可处理的文档"), "空文件夹");
  assert(await js(text("旧版或带宏格式，请先另存为标准格式")) && (await js(`!!${dlg("重选文件夹")}`)) && !(await js(`[...document.querySelectorAll('[role="dialog"] button')].some(b => b.textContent.startsWith("开始扫描"))`)), "空文件夹态不对");
  await js(`window.__mockFolder = "/Users/demo/Desktop/超限底稿"`);
  await js(`${dlg("重选文件夹")}.click()`);
  await waitFor(text("文件夹内待处理文件超出单批上限"), "超限提示");
  assert(await js(`${dlg("扫描 230 份")}.disabled`), "超限时应禁止开始");
  await key("Escape", 0, "Escape", 27);
  await waitFor(`!document.querySelector('[role="dialog"]')`, "Esc 关闭");
  await js(`window.__mockFolder = undefined`);
});

await flow("文件夹（项目）：拖入已脱敏文件夹整批回传还原，按原相对目录输出到「原文件夹名_还原」", async () => {
  await unlockProject("project=1");
  await drop(["/Users/demo/Desktop/2026尽调底稿_脱敏"]);
  await waitFor(text("文件夹批量处理 · 2026尽调底稿_脱敏"), "文件夹弹窗");
  await js(`${dlg("扫描 3 份")}.click()`);
  await waitFor(text("还原：3 份文件 · 来自文件夹「2026尽调底稿_脱敏」"), "批量还原预览");
  const [prev] = (await calls("doc_preview_restore")).slice(-1);
  assert(prev.source.kind === "Files" && prev.source.folderRoot === "/Users/demo/Desktop/2026尽调底稿_脱敏" && prev.source.paths.length === 3, `还原预览请求不对：${JSON.stringify(prev.source)}`);
  await clickText("一键还原");
  await waitFor(text("打开输出文件夹"), "还原完成");
  const [save] = (await calls("doc_save_restored")).slice(-1);
  assert(save.preserveDirectoryStructure === true, "应按原目录还原");
  assert(await js(text("02-财务/")) && (await js(text("待核对 5 处"))), "完成页应逐份列出相对路径与待核对数");
});

await flow("PPT 与 CSV：备注/图表缓存说明、内嵌表格默认联动脱敏、CSV 金额列按建议预选并随导出提交；旧版 .ppt 单独拦截", async () => {
  await open("");
  await drop(["/Users/demo/Desktop/旧版路演.ppt"]);
  await waitFor(text("不支持旧版或带宏的演示文稿"), "旧版 PPT 拦截");
  await drop(["/Users/demo/Desktop/合成路演材料.pptx", "/Users/demo/Desktop/合成交易流水.csv"]);
  await waitFor(`!!document.querySelector('section[aria-label="脱敏摘要"] [data-row]')`, "摘要");
  await js(`document.querySelector('footer[data-gate="actionbar"] > button').click()`);
  await waitFor(text("含 4 页演讲者备注、2 条批注，导出时将同步脱敏并清除批注作者"), "备注说明");
  assert(await js(text("含 2 处图表缓存数据，导出时将同步清理或更新，避免图表底层残留原文")), "缺少图表缓存说明");
  const books = `[...document.querySelectorAll('footer label')].find(l => l.textContent === "联动脱敏内嵌表格并保留图表数据（推荐）")?.querySelector('input')`;
  assert(await js(`${books}.checked`), "内嵌表格应默认联动脱敏");
  await js(`${colsBtn}.click()`);
  const csvInputs = `document.querySelectorAll('[data-table="CSV"] input')`;
  await waitFor(`${csvInputs}.length === 2`, "CSV 表格明细");
  assert(await js(`${csvInputs}[0].checked && !${csvInputs}[1].checked`), "CSV 应按建议预选金额列");
  await js(`${csvInputs}[1].click()`);
  await decide("星屿", false);
  await settled();

  await clickText("一键导出");
  await waitFor(text("已导出 2 份"), "导出完成");
  const [req] = (await calls("quick_export_masked")).slice(-1);
  const ppt = req.filePolicies.find((p) => p.fileId === "f0");
  const csv = req.filePolicies.find((p) => p.fileId === "f1");
  assert(ppt.pptEmbeddedWorkbookPolicy === "MaskEmbeddedWorkbooks" && csv.selectedCsvColumns.join() === "C,D", `文件策略不对：${JSON.stringify(req.filePolicies)}`);
});

await flow("CSV 公式安全校验阻断：排除此文件后才可导出", async () => {
  await open("");
  await drop(["/Users/demo/Desktop/合成公式表.csv", "/Users/demo/Desktop/合成股权转让协议.docx"]);
  await waitFor(text("有 1 项需处理，暂不能导出"), "阻断");
  await decide("星屿", false);
  await settled();
  assert(await js(`[...document.querySelectorAll('footer button')].find(b => b.textContent.includes("一键导出")).disabled`), "阻断时主按钮应禁用");
  await js(`[...document.querySelectorAll('footer label')].find(l => l.textContent === "排除此文件").querySelector('input').click()`);
  await waitFor(`![...document.querySelectorAll('footer button')].find(b => b.textContent.includes("一键导出")).disabled`, "排除后可导出");
});

await flow("地区轻确认：取消不改计划，默认替换时提示联动，手选公共机构保持不变", async () => {
  await open("");
  await drop(["/Users/demo/Desktop/合成协议.docx"]);
  await waitFor(`!!${regionSwitch("全选")}`, "地区名分组");
  await js(`${regionSwitch("全选")}.click()`);
  await waitFor(text("同时替换含这些地名的公共机构？"), "轻确认");
  await key("Escape", 0, "Escape", 27);
  await waitFor(`!document.querySelector('[role="dialog"]')`, "取消联动");
  assert(!(await planEdits()).length, "取消不应碰计划");
  await open("regions=1");
  await drop(["/Users/demo/Desktop/合成协议.docx"]);
  await waitFor(`!!document.querySelector('[data-region-banner]')`, "默认勾选的冲突提示");
  await js(`${rowCheckbox("合成市金融监管局")}.click()`);
  await settled();
  await js(`document.querySelector('[data-region-banner] button').click()`);
  await settled();
  await js(`${regionSwitch("取消全选")}.click()`);
  await settled();
  assert(await js(`${rowCheckbox("合成市金融监管局")}.checked && !${rowCheckbox("合成市中级人民法院")}.checked`), "取消仅撤销联动项");
});

await flow("设置：三档本地识别与文件夹快捷键", async () => {
  await open("sixHints=1");
  await js(`document.querySelector('button[aria-label="设置与帮助"]').click()`);
  await waitFor(`document.querySelectorAll('[data-recognition] [data-mode]').length === 3`, "三档识别方式");

  await js(`document.querySelector("[data-advanced] summary").click()`);
  assert(await js(text("Ctrl/Cmd + Shift + O")), "快捷键表缺少选择文件夹");
});

await flow("交接包：导出校验交接口令；导入同名冲突默认另存为新项目并必经恢复码，覆盖需二次确认", async () => {
  await unlockProject("project=1");
  // 模拟同一交接包保留项目 ID。导入前留在旧项目的导出结果页。
  await drop(["/Users/demo/Desktop/合成股权转让协议.docx"]);
  await waitFor(`!!document.querySelector('[id="main"] > div:not([hidden]) section[aria-label="脱敏摘要"] [data-row]')`, "项目摘要");
  await decide("星屿", true);
  await projectExport();
  await clickText("交接包");
  await waitFor(text("导出项目加密交接包 · 合成尽调项目"), "导出弹窗");
  await clickText("选择…", '[role="dialog"] button');
  await waitFor(text("/Users/demo/Desktop/2026尽调底稿"), "保存位置");
  const pw = (i) => `document.querySelectorAll('[role="dialog"] input[type=password]')[${i}]`;
  await setInput(`[role="dialog"] input[placeholder="设置交接口令"]`, "合成交接口令");
  await setInput(`[role="dialog"] input[placeholder="再次输入"]`, "不一致");
  await js(`${dlg("加密并导出交接包")}.click()`);
  await waitFor(text("两次输入的交接口令不一致"), "口令不一致提示");
  await setInput(`[role="dialog"] input[placeholder="再次输入"]`, "合成交接口令");
  await js(`${dlg("加密并导出交接包")}.click()`);
  await waitFor(text("已导出加密交接包"), "导出完成");
  const [exp] = (await calls("vault_export_pack")).slice(-1);
  assert(exp.passwordMode === "DedicatedPassphrase" && exp.password === "合成交接口令" && exp.autoSuffixOnExists === true, "导出请求不对");
  await js(`${dlg("完成")}.click()`);
  // 窄窗时项目栏收进抽屉，先展开再点「导入交接包」。
  if (!(await js(`[...document.querySelectorAll('aside[aria-label="项目列表"] button')].some(b => b.textContent === "导入交接包")`))) await js(`document.querySelector('button[aria-label="展开项目列表"]').click()`);
  void pw;
  await clickText("导入交接包", 'aside[aria-label="项目列表"] button');
  await waitFor(text("导入项目加密交接包"), "导入第 1 步");
  await clickText("选择文件…", '[role="dialog"] button');
  await setInput(`[role="dialog"] input[type=password]`, "错误口令");
  await js(`${dlg("解密并核对内容")}.click()`);
  await waitFor(text("交接口令不正确或交接包已损坏"), "口令错");
  await setInput(`[role="dialog"] input[type=password]`, "合成交接口令");
  await js(`${dlg("解密并核对内容")}.click()`);
  await waitFor(text("本机已有同名项目文件夹「合成尽调项目」"), "冲突保护");
  assert(await js(`document.querySelector('[role="dialog"] input[name="pack-strategy"]').checked && document.querySelector('[role="dialog"] input[data-autofocus]').value === "合成尽调项目_导入"`), "默认应另存为新项目并给出不重名建议");
  await js(`document.querySelectorAll('[role="dialog"] input[name="pack-strategy"]')[1].click()`);
  await waitFor(`${dlg("确认覆盖并打开项目")}?.disabled === true`, "覆盖需勾选确认");
  await js(`document.querySelectorAll('[role="dialog"] input[name="pack-strategy"]')[0].click()`);
  await js(`${dlg("确认导入并打开项目")}.click()`);
  await waitFor(text("请立即抄写并妥善保存恢复码"), "恢复码强门禁");
  await key("Escape", 0, "Escape", 27);
  assert(await js(text("请立即抄写并妥善保存恢复码")), "恢复码弹窗不应被 Esc 关闭");
  await js(`document.querySelectorAll('[role="dialog"] input[type=checkbox]').forEach(c => c.click())`);
  await clickText("已保存，进入");
  await waitFor(text("已导入交接包并打开项目"), "导入完成");
  assert(!(await js(text("已导出 1 份"))), "交接包保留原项目 ID，导入后须重建处理页，不能带入原项目导出结果");
  await waitFor(text("本项目外发记录"), "导入后应打开项目处理首页");
  const [imp] = (await calls("vault_import_pack")).slice(-1);
  assert(imp.conflictStrategy === "CreateNew" && imp.targetDirName === "合成尽调项目_导入" && imp.localPasswordMode === "ReusePackPassword", `导入请求不对：${JSON.stringify(imp)}`);
});

await flow("记录页：外发批次行尾补导核对单，自检拦截给出人话说明", async () => {
  await unlockProject("project=1&leak=1");
  await drop(["/Users/demo/Desktop/合成股权转让协议.docx"]);
  await waitFor(`!!document.querySelector('[id="main"] > div:not([hidden]) section[aria-label="脱敏摘要"] [data-row]')`, "项目摘要");
  await decide("星屿", true);
  await projectExport();
  await clickText("记录", '[data-gate="subbar"] [role="tab"]');
  await clickText("导出核对单");
  await waitFor(text("请选择保存核对单的文件夹"), "记录页需选择保存位置");
  assert(await js(`${dlg("导出核对单")}.disabled`), "未选位置时不可导出");
  await clickText("选择…", '[role="dialog"] button');
  await js(`${dlg("导出核对单")}.click()`);
  await waitFor(text("核对单自检发现疑似原文残留，已阻止写出"), "自检拦截");
  assert((await calls("doc_export_audit_report")).length === 1, "应调用项目核对单命令");
});

await close();
const failed = results.filter((r) => !r[1]);
console.log(`\n${results.length - failed.length}/${results.length} 条流程通过`);
if (errors.length) console.log(`页面报错：\n${[...new Set(errors)].join("\n")}`);
process.exit(failed.length || errors.length ? 1 : 0);
