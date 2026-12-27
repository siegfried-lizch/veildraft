// 多视口与 DPI 回归，覆盖导出、复筛、设置与识别对比。
// ONLY=关键字 只跑匹配的场景。
// 先运行 scripts/preview.mjs 打包模拟后端预览，再用无头 Chrome 依次核验各场景与缩放组合
// 逐组断言并保存截图。
//   1. 零外层滚动条  2. 顶栏 44±1px 且子控件不折行  3. 区块包围盒零重叠  4. 底部操作栏不被裁切  5. 界面零工程黑话
// S6–S10 另带各自的重点断言（抽屉不挤压、底栏不折行、划词条不遮正文、弹窗按钮可见、冲突项不横向溢出等）。
// 任一断言失败即以非零码退出。截图与报告写到 target/dpi-gate/（不进入安装包）。
import { mkdir, rm, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { CHROME, sleep, startHarness } from "./cdp.mjs";

const OUT = fileURLToPath(new URL("../../../target/dpi-gate/", import.meta.url));
const SIZES = [
  [880, 600],
  [1100, 720],
  [1366, 768],
];
const SCALES = [1, 1.25, 1.5, 1.75];
const { cdp, js, waitFor, text, click, clickText, drop, open, close, errors } = await startHarness();
const setInput = (sel, v) =>
  js(`(() => { const el = document.querySelector(${JSON.stringify(sel)}); const proto = el instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype; Object.getOwnPropertyDescriptor(proto, 'value').set.call(el, ${JSON.stringify(v)}); el.dispatchEvent(new Event('input', { bubbles: true })); return true; })()`);
/** 一键替换地区遇到含地名的保留公共机构时先弹轻确认；只替换地区以复现「机构名里仍有原文」。 */
async function hideRegionsOnly() {
  await clickText("全选", "button[data-select-all=region]");
  await waitFor(text("同时替换含这些地名的公共机构？"), "地区轻确认");
  await js(`document.querySelector('[role="dialog"] input[type=checkbox]').click()`);
  await clickText("仅替换地区（3 项）", '[role="dialog"] button');
  await waitFor(`!document.querySelector('[role="dialog"]')`, "轻确认关闭");
}
async function projectOpen(query) {
  await open(query);
  await clickText("项目", 'header [role="tab"]');
  await waitFor(`!!document.querySelector('[data-gate="subbar"]')`, "项目子栏");
}
/** 元素在视口内完整可见、自身无横向溢出。 */
const FITS = `(sel, label) => {
  const out = [];
  for (const el of document.querySelectorAll(sel)) {
    const r = el.getBoundingClientRect();
    if (!r.width) continue;
    if (r.left < -0.5 || r.right > innerWidth + 0.5 || r.top < -0.5 || r.bottom > innerHeight + 0.5) out.push(label + '超出视口');
    if (el.scrollWidth > el.clientWidth + 1) out.push(label + '横向溢出');
  }
  return out;
}`;

/** 地区名场景：顶部地区开关完整可见、摘要顶栏不横向溢出、地区行不折行。 */
const REGION_CHECK = `(() => { const fits = (${FITS}); const f = [];
  const section = document.querySelector('[id="main"] > div:not([hidden]) section[aria-label="脱敏摘要"]');
  const bar = section.firstElementChild;
  if (bar.scrollWidth > bar.clientWidth + 1) f.push('摘要顶栏横向溢出');
  const sw = section.querySelector('button[data-select-all="region"]');
  if (!sw) f.push('缺少地区名「全选」按钮');
  const group = section.querySelector('[role="group"][aria-label="地区名"]');
  if (!group) f.push('缺少地区名分组');
  else if ([...group.querySelectorAll('[data-row]')].some((r) => r.getBoundingClientRect().height > 37 || r.scrollWidth > r.clientWidth + 1)) f.push('地区行折行或溢出');
  return [...f, ...fits('[id="main"] > div:not([hidden]) button[data-select-all="region"]', '地区全选'), ...fits('footer[data-gate="actionbar"] button', '底栏按钮')]; })()`;

/** 残留弹窗：完整可见、底栏按钮可见、每组一行不溢出。 */
const RESIDUE_CHECK = `(() => { const fits = (${FITS}); const f = [];
  for (const li of document.querySelectorAll('[aria-label="残留明细"] > li > div')) if (li.scrollWidth > li.clientWidth + 1) f.push('残留组标题溢出');
  return [...f, ...fits('[role="dialog"]', '弹窗'), ...fits('[role="dialog"] > div:last-child button', '弹窗底栏按钮')]; })()`;

/** 短简称待办条完整可见、单行不溢出；底栏只讲文件风险，主按钮禁用并悬停说明原因。数值开关在底栏、摘要顶部不再有数值条。 */
const SHORT_CHECK = `(() => { const fits = (${FITS}); const f = [];
  const root = '[id="main"] > div:not([hidden]) ';
  const bar = document.querySelector(root + '[data-short-bar]');
  if (!bar) return ['缺少短简称待办条'];
  if (bar.getBoundingClientRect().height > 41) f.push('待办条折行');
  const labels = [...bar.querySelectorAll('button')].map((b) => b.innerText.trim());
  if (labels.join('|') !== '定位|全替换|全保留') f.push('待办条按钮不对：' + labels.join('|'));
  if (!bar.innerText.includes('“星屿”')) f.push('待办条未点名短简称');
  if (document.querySelector('[data-numeric-strip]')) f.push('摘要顶部仍有数值条');
  const foot = [...document.querySelectorAll('footer[data-gate="actionbar"]')].find((x) => x.offsetParent);
  if (!foot.querySelector('[data-numeric-controls]')) f.push('底栏缺少数值开关');
  if (/短简称/.test(foot.querySelector('button').innerText)) f.push('底栏风险条仍被短简称覆盖');
  const hint = foot.querySelector('[data-primary-hint]');
  if (!hint || !hint.querySelector('button').disabled) f.push('主按钮应禁用并带悬停说明');
  return [...f, ...fits(root + '[data-short-bar] button', '待办条按钮'), ...fits('footer[data-gate="actionbar"] > div:last-child button', '底栏按钮')]; })()`;

/** 底栏左右分区：左侧数值整体区（金额 · 比率 · 其他定量数据三个同款「名称 + 总处数 + 下拉」+ 表格明细），右侧输出操作区（项目 PDF + 输出到）紧挨一键导出；
 *  同排不折行、不裁切、主按钮完整可见、命中数可读。数值控件按「类别:当前显示」比对，如 amount:部分缩放。 */
const ACTIONBAR_CHECK = (left, right) => `(() => { const fits = (${FITS}); const f = [];
  const foot = [...document.querySelectorAll('footer[data-gate="actionbar"]')].find((x) => x.offsetParent);
  const row = foot.querySelector('[data-bar-row]'), box = row.querySelector('[data-bar-controls]'), out = row.querySelector('[data-bar-output]');
  if (Math.abs(row.getBoundingClientRect().height - 48) > 0.5) f.push('底栏操作行高度 ' + row.getBoundingClientRect().height.toFixed(1));
  if (box.scrollWidth > box.clientWidth + 1) f.push('底栏数值区被裁切 ' + box.scrollWidth + ' > ' + box.clientWidth + '（data-fit=' + (row.dataset.fit || 0) + '）');
  if (!out) return [...f, '缺少右侧输出区'];
  // 原生下拉的 scrollWidth 不反映选中项是否被「…」截断：用同字体实测文字宽度对比内容区宽度。
  const ctx = document.createElement('canvas').getContext('2d');
  const textOver = (sel) => { const cs = getComputedStyle(sel); ctx.font = cs.fontWeight + ' ' + cs.fontSize + ' ' + cs.fontFamily; return ctx.measureText(sel.options[sel.selectedIndex].text).width > sel.clientWidth - parseFloat(cs.paddingLeft) - parseFloat(cs.paddingRight) + 0.5; };
  const name = (it) => { const sel = it.querySelector('select'); const shown = sel ? sel.options[sel.selectedIndex].text : it.getAttribute('aria-label') || it.innerText.trim(); return it.dataset.numeric ? it.dataset.numeric + ':' + shown : shown; };
  const zone = (el, items, want, label) => {
    const b = el.getBoundingClientRect();
    for (const it of items) {
      const r = it.getBoundingClientRect();
      if (r.left < b.left - 0.5 || r.right > b.right + 0.5) f.push(label + '控件越界：' + name(it));
      if (r.height > 33) f.push(label + '控件折行：' + name(it));
      const sel = it.querySelector('select');
      if (sel && (sel.scrollWidth > sel.clientWidth + 1 || textOver(sel))) f.push('下拉选中项被截断：' + name(it));
      if (it.dataset.numeric) { const n = it.querySelector('b'); if (!n || !n.offsetWidth || !/^\\d+$/.test(n.innerText)) f.push('命中数不可读：' + it.dataset.numeric); if (!it.title.includes('处')) f.push('缺少悬停完整说明：' + it.dataset.numeric); }
    }
    const names = items.map(name);
    if (names.join('|') !== want.join('|')) f.push(label + '顺序不对：' + names.join('|'));
  };
  const leftItems = [...box.querySelectorAll(':scope > :not([data-numeric-controls]), :scope > [data-numeric-controls] > *')];
  const rightItems = [...out.children].filter((x) => !x.hasAttribute('aria-hidden'));
  zone(box, leftItems, ${JSON.stringify(left)}, '左侧数值区');
  zone(out, rightItems, ${JSON.stringify(right)}, '右侧输出区');
  if (!leftItems[0]?.matches('[data-numeric="amount"]') || !leftItems[1]?.matches('[data-numeric="ratio"]')) f.push('左侧应以金额开头、比率紧跟');
  const kinds = leftItems.filter((x) => x.dataset.numeric);
  if (kinds.some((x) => !x.querySelector('label') || !x.querySelector('select') || x.querySelector('button'))) f.push('三类数值应为同款「名称 + 总处数 + 下拉」');
  if (/（弱）|定量(?!数据)/.test(box.innerText.replace(/其他定量数据/g, ''))) f.push('底栏仍有「（弱）」或单独的「定量」');
  const cols = box.querySelector('[data-numeric-columns-open]');
  if (!cols || cols.getAttribute('aria-expanded') !== 'false' || !cols.querySelector('svg') || cols.title !== '按表格明细勾选') f.push('表格明细应为带箭头、悬停「按表格明细勾选」的收起态开关');
  const main = [...row.querySelectorAll(':scope > span button')].find((x) => x.innerText.includes('一键导出'));
  if (!main) f.push('主按钮缺失');
  else {
    const r = main.getBoundingClientRect(), o = out.getBoundingClientRect();
    if (r.right > innerWidth + 0.5 || main.scrollWidth > main.clientWidth + 1) f.push('主按钮被挤出或裁切');
    if (r.left - o.right > 13 || r.left < o.right - 0.5) f.push('输出到没有紧挨一键导出：间距 ' + (r.left - o.right).toFixed(1));
    if (!rightItems.at(-1)?.querySelector('select') || !rightItems.at(-1).innerText.includes('原文件夹')) f.push('紧挨一键导出的应是「输出到」');
  }
  if (box.getBoundingClientRect().left - row.getBoundingClientRect().left > 13) f.push('数值区没有靠左');
  if (document.querySelector('[data-numeric-strip]')) f.push('摘要顶部仍有数值条');
  if (foot.querySelector('[data-drawer]')) f.push('默认不应展开任何抽屉');
  return [...f, ...fits('footer[data-gate="actionbar"] [data-bar-row] button', '底栏按钮')]; })()`;

/** 「表格明细」专属抽屉：只开这一个抽屉、风险面板不出现；顶部汇总一行 + 定量全选 + 收起；表列勾选框直接可见、不横向溢出；底栏操作行不受影响。 */
const COLUMNS_CHECK = (bigDoc) => `(() => { const fits = (${FITS}); const f = [];
  const foot = [...document.querySelectorAll('footer[data-gate="actionbar"]')].find((x) => x.offsetParent);
  const drawers = [...foot.querySelectorAll('[data-drawer]')].map((d) => d.dataset.drawer);
  if (drawers.join() !== 'columns') f.push('抽屉不对：' + (drawers.join() || '无'));
  const pane = foot.querySelector('[data-drawer="columns"]');
  if (!pane) return f;
  if (pane.querySelector('[data-risk-panel]')) f.push('表格数值列抽屉混入了风险面板');
  const p = pane.getBoundingClientRect();
  if (p.height > innerHeight * 0.38 + 1) f.push('抽屉超过 38vh：' + p.height.toFixed(0));
  const head = pane.querySelector('[data-numeric-columns] > div');
  if (head.getBoundingClientRect().height > 37) f.push('抽屉汇总行折行');
  const sum = pane.querySelector('[data-numeric-columns-summary]');
  if (!/^\\d+ 张表 · 金额 \\d+\\/\\d+ 列 · 比率 \\d+\\/\\d+ 列 · 其他定量数据 \\d+\\/\\d+ 列$/.test(sum.innerText.trim())) f.push('汇总行口径不对：' + sum.innerText.trim());
  if (sum.scrollWidth > sum.clientWidth + 1) f.push('汇总行被截断');
  const btns = [...head.querySelectorAll('button')].map((b) => b.innerText.trim());
  if (btns.join('|') !== '收起') f.push('汇总行只留「收起」：' + btns.join('|'));
  if (pane.querySelector('[data-kind] input:disabled')) f.push('三类表格列都应可逐列勾选');
  const firstBox = pane.querySelector('[data-table] input[type="checkbox"]');
  if (!firstBox) f.push('点开后没有直接列出勾选框');
  else { const r = firstBox.getBoundingClientRect(); if (r.top < p.top || r.bottom > p.bottom) f.push('首个勾选框不在可视区'); }
  ${bigDoc ? `const big = [...pane.querySelectorAll('[data-file]')].find((x) => x.innerText.includes('43 张表'));
  if (!big || big.querySelectorAll('[data-table]').length !== 43) f.push('大文档 43 张表应全部直接列出');` : ""}
  for (const r of pane.querySelectorAll('[data-table], [data-file] > button')) if (r.scrollWidth > r.clientWidth + 1) f.push('选列行横向溢出');
  const toggle = foot.querySelector('[data-numeric-columns-open]');
  if (toggle.getAttribute('aria-expanded') !== 'true') f.push('表格明细未显示展开态');
  const row = foot.querySelector('[data-bar-row]');
  if (Math.abs(row.getBoundingClientRect().height - 48) > 0.5) f.push('底栏操作行高度变化');
  return [...f, ...fits('footer[data-gate="actionbar"] [data-bar-row] button', '底栏按钮'), ...fits('footer [data-numeric-columns] > div:first-child button', '抽屉按钮')]; })()`;
/** 底栏实拍视口：1366×768@100%、1280×720@125%（CSS 1024×576）、880×600@150%，并补齐 1100×720。 */
const BAR_SIZES = [
  [880, 600],
  [1024, 576],
  [1100, 720],
  [1366, 768],
];

/** 实拍视口：880×600、1024×576（1280×720@125%）、1366×768。 */
const SIX_HINTS_SIZES = [
  [880, 600],
  [1024, 576],
  [1366, 768],
];
/** 识别方式三档卡片：标题右侧纯本地标注、卡片顺序与选中、本机推荐、未安装置灰、低内存轻提示单行、对比入口完整可见。 */
const RECOGNITION_CHECK = ({ checked, recommended, missing, lowMemory }) => `(() => { const fits = (${FITS}); const f = [];
  const box = document.querySelector('[data-recognition]');
  const cards = [...box.querySelectorAll('label[data-mode]')];
  if (cards.map((c) => c.dataset.mode).join('|') !== 'ruleOnly|localLite|localLarge') f.push('卡片顺序不对');
  const titles = cards.map((c) => c.querySelector('span span span').innerText.trim());
  if (titles.join('|') !== '纯规则|均衡识别|精细识别') f.push('卡片标题不对：' + titles.join('|'));
  if (!document.querySelector('[data-recognition-tagline]')?.innerText.includes('纯本地运行，不联网不上传')) f.push('缺少「纯本地运行，不联网不上传」');
  const on = cards.find((c) => c.querySelector('input').checked);
  if (on?.dataset.mode !== ${JSON.stringify(checked)}) f.push('选中档不对：' + on?.dataset.mode);
  const rec = cards.filter((c) => c.innerText.includes('本机推荐')).map((c) => c.dataset.mode);
  if (rec.join() !== ${JSON.stringify(recommended)}) f.push('本机推荐标在 ' + rec.join());
  const off = cards.filter((c) => c.querySelector('input').disabled).map((c) => c.dataset.mode);
  if (off.join() !== ${JSON.stringify(missing.join())}) f.push('置灰档不对：' + off.join());
  for (const c of cards.filter((c) => c.querySelector('input').disabled)) if (!c.innerText.includes('未安装')) f.push('置灰档缺少「未安装」');
  for (const c of cards) { const r = c.getBoundingClientRect(); if (r.height > 52 || c.scrollWidth > c.clientWidth + 1) f.push('卡片折行或溢出：' + c.dataset.mode + ' ' + r.height.toFixed(1)); }
  const low = document.querySelector('[data-low-memory]');
  if (!!low !== ${lowMemory}) f.push('低内存轻提示显示不对');
  if (low && (low.getBoundingClientRect().height > 20 || low.innerText.trim() !== '精细识别额外占约 0.9 GB 内存，建议关闭大型软件使用')) f.push('低内存轻提示应为单行终稿');
  if (document.querySelector('[role="dialog"]')) f.push('选档不应弹窗');
  return [...f, ...fits('aside[aria-label="设置与帮助"]', '设置抽屉'), ...fits('[data-compare-open]', '对比入口')]; })()`;
const FOOT = `[...document.querySelectorAll('footer[data-gate="actionbar"]')].find((x) => x.offsetParent)`;
/** 底栏三类数值下拉选值（原生 select 派发 change）。 */
async function pickNumeric(kind, value) {
  await js(`(() => { const sel = ${FOOT}.querySelector('[data-numeric="${kind}"] select'); Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value').set.call(sel, ${JSON.stringify(value)}); sel.dispatchEvent(new Event('change', { bubbles: true })); return true; })()`);
}
/** 选随机等比缩放并在风险弹窗里确认。 */
async function pickScale() {
  await pickNumeric("amount", "Scale");
  await waitFor(`!!document.querySelector('[role="dialog"]') && document.querySelector('[role="dialog"]').innerText.includes('随机等比缩放')`, "缩放风险弹窗");
  await js(`document.querySelector('[role="dialog"] input[type="checkbox"]').click()`);
  await clickText("开启缩放", '[role="dialog"] button');
  await waitFor(`${FOOT}.querySelector('[data-numeric="amount"] select').value === 'Scale'`, "金额已缩放");
}
/** 在表格明细抽屉里取消某张表的某列，再收起抽屉。 */
async function uncheck(cells) {
  await js(`${FOOT}.querySelector('[data-numeric-columns-open]').click()`);
  await waitFor(`!!${FOOT}.querySelector('[data-drawer="columns"] [data-table]')`, "表格明细抽屉");
  for (const [table, ref, kind] of cells) {
    await js(`(() => { const box = [...${FOOT}.querySelectorAll('[data-drawer="columns"] [data-table="${table}"] [data-kind="${kind}"] label')].find((l) => l.title.startsWith('${ref} 列'))?.querySelector('input'); if (box?.checked) box.click(); return !!box; })()`);
    await sleep(40);
  }
  await js(`${FOOT}.querySelector('[data-numeric-columns-open]').click()`);
  await waitFor(`!${FOOT}.querySelector('[data-drawer="columns"]')`, "收起表格明细");
}
/** 顶栏实时加总口径：「将替换 X 处敏感词 · Y 处数据」，悬停有去重词条数与三类分项。 */
const TOTAL_CHECK = (y) => `(() => { const f = []; const t = document.querySelector('[id="main"] > div:not([hidden]) [data-total]');
  if (!t) return ['缺少顶栏加总'];
  if (!/^将替换\\s*\\d+\\s*处敏感词\\s*·\\s*\\d+\\s*处数据$/.test(t.innerText.trim())) f.push('顶栏加总口径不对：' + t.innerText.trim());
  ${y === undefined ? "" : `if (t.querySelector('[data-total-data]')?.innerText !== '${y}') f.push('数据处数应为 ${y}：' + t.querySelector('[data-total-data]')?.innerText);`}
  if (!/去重/.test(t.title) || !/金额 \\d+ · 比率 \\d+ · 其他定量数据 \\d+/.test(t.title)) f.push('顶栏悬停缺少去重词条数或三类分项');
  if (t.scrollWidth > t.clientWidth + 1) f.push('顶栏加总被截断');
  return f; })()`;

/** 本批短简称必须先明确选择：极速与项目都点「不替换」。 */
async function decideShort() {
  await js(`[...document.querySelectorAll('[id="main"] > div:not([hidden]) section[aria-label="脱敏摘要"] [data-row] button')].filter((b) => b.innerText === '不替换').forEach((b) => b.click())`);
  await waitFor(`![...document.querySelectorAll('[id="main"] > div:not([hidden]) section[aria-label="脱敏摘要"] [data-row] button')].some((b) => b.innerText === '不替换')`, "短简称已处理");
  await sleep(30);
  await waitFor(`!window.__planBusy`, "计划编辑落定");
  await sleep(60);
}

const SCENES = [
  {
    key: "1-quick-empty",
    label: "极速空态（最近处理含跨机不可解行）",
    async setup() {
      await open("");
      await waitFor(text("由其他电脑生成，本机无法解密"), "最近处理列表");
    },
  },
  {
    key: "2-quick-mask",
    label: "极速脱敏摘要 + 上下文抽屉 + 公共机构保留区",
    async setup() {
      await open("");
      await drop(["/Users/demo/Desktop/合成股权转让协议.docx", "/Users/demo/Desktop/合成估值表.xlsx"]);
      await waitFor(`!!document.querySelector('section[aria-label="脱敏摘要"] [data-row]')`, "脱敏摘要");
      await waitFor(text("公共机构默认保留（"), "公共机构分组");
      await js(`document.querySelector('section[aria-label="脱敏摘要"] [data-row] button[aria-label^="看原文"]').click()`);
      await waitFor(`!!document.querySelector('aside[aria-label="上下文对照"] mark')`, "上下文抽屉");
    },
  },
  {
    key: "3-quick-restore",
    label: "极速自动判流还原摘要",
    async setup() {
      await open("");
      await drop(["/Users/demo/Desktop/合成股权转让协议_脱敏_K7Q2.docx"]);
      await waitFor(text("已匹配"), "还原摘要");
    },
  },
  {
    key: "4-project",
    label: "项目模式（左栏 + 复用摘要）",
    async setup() {
      await open("project=1");
      await clickText("项目", 'header [role="tab"]');
      await waitFor(`!!document.querySelector('[data-gate="subbar"]')`, "项目子栏");
      await drop(["/Users/demo/Desktop/合成股权转让协议.docx"]);
      await waitFor(`!!document.querySelector('[id="main"] > div:not([hidden]) section[aria-label="脱敏摘要"] [data-row]')`, "项目摘要");
    },
  },
  {
    key: "5-settings",
    label: "设置与帮助抽屉",
    async setup() {
      await open("");
      await click('button[aria-label="设置与帮助"]');
      await waitFor(`!!document.querySelector('aside[aria-label="设置与帮助"]')`, "设置抽屉");
    },
  },
  {
    key: "6-restore-confirm",
    label: "S6 还原疑似项确认（已勾选 + 未勾选 + 不可确认 + 上下文抽屉）",
    async setup() {
      await open("");
      await drop(["/Users/demo/Desktop/合成股权转让协议_脱敏_K7Q2.docx"]);
      await waitFor(`!!document.querySelector('[data-key="f0-s0"] input')`, "疑似项");
      await js(`document.querySelector('[data-key="f0-s0"] input').click()`);
      await js(`document.querySelector('[data-key="f0-s3"] button').click()`);
      await waitFor(text("当前项目/记录里没有这个代号"), "不可确认项抽屉");
    },
    check: `(() => { const fits = (${FITS}); const f = [];
      const rows = [...document.querySelectorAll('ul[aria-label^="还原核验明细"] li[data-key]')];
      if (rows.some((r) => r.getBoundingClientRect().height > 37)) f.push('明细行折行');
      const list = document.querySelector('ul[aria-label^="还原核验明细"]').getBoundingClientRect();
      if (list.width < 300) f.push('明细列表被挤压');
      if (!document.querySelector('[data-key="f0-s0"] input').checked || document.querySelector('[data-key="f0-s2"] input').checked) f.push('勾选态不对');
      return [...f, ...fits('aside[aria-label="上下文对照"]', '抽屉'), ...fits('footer[data-gate="actionbar"] button', '底栏按钮')]; })()`,
  },
  {
    key: "7-project-paste",
    // 本地识别模型已就绪，不出现规则模式提醒。
    ai: true,
    label: "S7 项目粘贴文字同屏摘要（低置信分组默认收起 + 金额 + 附提醒）",
    async setup() {
      await projectOpen("project=1&ai=1");
      await js(`window.__mock.clipboard = window.__mockSample + "\\n联系人幻星舟。"`);
      await clickText("粘贴文字", '[id="main"] > div:not([hidden]) button');
      await waitFor(text("脱敏并复制"), "项目文字摘要");
      await waitFor(text("低置信默认保留（1 项）"), "低置信分组头");
    },
    check: `(() => { const fits = (${FITS}); const f = [];
      const bar = document.querySelector('footer[data-gate="actionbar"] > div.h-12');
      if (bar.scrollWidth > bar.clientWidth + 1) f.push('底栏控件横向溢出');
      if ([...bar.querySelectorAll('button, label, select')].some((e) => e.getBoundingClientRect().height > 42)) f.push('底栏控件折行');
      if (document.body.innerText.includes('输出到：')) f.push('出现了多余的输出到文件夹');
      if (!document.body.innerText.includes('附代号提醒') || !${FOOT}?.querySelector('[data-numeric="amount"] select')) f.push('缺少附提醒或金额选择');
      return [...f, ...fits('footer[data-gate="actionbar"] button', '底栏按钮')]; })()`,
  },
  {
    key: "8-fulltext",
    label: "S8 查看全文补漏（多文件 + 搜索命中 + 划词补录态）",
    async setup() {
      await open("");
      await drop(["/Users/demo/Desktop/合成股权转让协议.docx", "/Users/demo/Desktop/合成估值表.xlsx"]);
      await waitFor(`!!document.querySelector('section[aria-label="脱敏摘要"] [data-row]')`, "摘要");
      await clickText("全文补漏");
      await waitFor(`!!document.querySelector('[data-fulltext-body] [data-text]')`, "全文");
      await setInput('input[aria-label^="搜索原文关键词"]', "启明");
      await waitFor(`!!document.querySelector('[data-match]')`, "搜索命中");
      await js(`(() => {
        const el = document.querySelector('[data-text="2"]'); const word = "启明新能源科技"; const at = el.textContent.indexOf(word);
        const point = (n) => { const w = document.createTreeWalker(el, NodeFilter.SHOW_TEXT); while (w.nextNode()) { const t = w.currentNode; if (n <= t.length) return [t, n]; n -= t.length; } };
        const r = document.createRange(); r.setStart(...point(at)); r.setEnd(...point(at + word.length)); getSelection().removeAllRanges(); getSelection().addRange(r); return true; })()`);
      await waitFor(text("补录“启明新能源科技”为："), "划词补录条");
    },
    check: `(() => { const fits = (${FITS}); const f = [];
      const bar = document.querySelector('div.h-10[aria-live]').getBoundingClientRect();
      const body = document.querySelector('[data-fulltext-body]');
      const b = body.getBoundingClientRect();
      if (Math.abs(bar.height - 40) > 1) f.push('划词补录条高度 ' + bar.height.toFixed(1));
      if (bar.bottom > b.top + 0.5) f.push('划词补录条遮挡正文');
      if (getComputedStyle(body).overflowY !== 'auto') f.push('正文未独立滚动');
      const ab = document.querySelector('footer[data-gate="actionbar"]').getBoundingClientRect();
      if (b.bottom > ab.top + 0.5) f.push('正文压住底栏');
      const top = document.querySelector('[data-fulltext-body]').previousElementSibling.previousElementSibling;
      if (top.scrollWidth > top.clientWidth + 1) f.push('全文顶栏横向溢出');
      return [...f, ...fits('div.h-10[aria-live] button, div.h-10[aria-live] select', '补录条控件'), ...fits('footer[data-gate="actionbar"] button', '底栏按钮')]; })()`,
  },
  {
    key: "9-bulk-import",
    label: "S9 项目词表批量导入预检弹窗（新增/追加/跳过/冲突）",
    async setup() {
      await projectOpen("project=1&seed=1");
      await clickText("词表", '[data-gate="subbar"] [role="tab"]');
      await clickText("批量导入");
      await waitFor(text("批量导入词条"), "导入弹窗");
      await setInput('[role="dialog"] textarea', "启明投资管理有限公司,公司,启明投资;启明\n星屿零号示例公司,公司,星屿示例\n虚拟人甲,人员\n[公司A],公司\n" + Array.from({ length: 16 }, (_, i) => `合成示例${i + 1}号有限公司`).join("\n"));
      await clickText("检查导入内容");
      await waitFor(text("批量导入 · 检查结果"), "预检结果");
    },
    check: `(() => { const fits = (${FITS}); const f = [];
      const wrap = document.querySelector('[role="dialog"] table').parentElement;
      if (wrap.scrollHeight <= wrap.clientHeight) f.push('明细表未在内部滚动');
      if (wrap.getBoundingClientRect().height > 261) f.push('明细表超过 260px');
      for (const t of ['新增', '追加别称', '重复跳过', '冲突跳过']) if (!document.querySelector('[role="dialog"]').innerText.includes(t)) f.push('缺少状态：' + t);
      return [...f, ...fits('[role="dialog"]', '弹窗'), ...fits('[role="dialog"] > div:last-child button', '弹窗底栏按钮')]; })()`,
  },
  {
    key: "10-merge",
    label: "S10 极速批次并入已有项目（冲突比对态）+ 窄窗最近处理行尾收拢",
    async setup() {
      await projectOpen("project=1&seed=1");
      await clickText("极速", 'header [role="tab"]');
      await waitFor(text("#K7Q2"), "最近处理");
      const row = `[...document.querySelectorAll('section[aria-label="最近处理"] li')].find(l => l.textContent.includes('K7Q2'))`;
      const wide = await js(`innerWidth >= 1040`);
      if (wide) await js(`[...${row}.querySelectorAll('button')].find(b => b.textContent === '并入项目').click()`);
      else {
        await js(`${row}.querySelector('[aria-haspopup="menu"]').click()`);
        await waitFor(`!!document.querySelector('[role="menu"]')`, "行尾菜单");
        await clickText("并入已有项目", '[role="menuitem"]');
      }
      await waitFor(text("将极速记录 #K7Q2 并入已有项目"), "并入弹窗");
      await clickText("比对词条");
      await waitFor(text("发现 2 处与目标项目不一致的词条"), "冲突比对");
    },
    check: `(() => { const fits = (${FITS}); const f = [];
      const rows = [...document.querySelectorAll('section[aria-label="最近处理"] li')];
      if (rows.some((r) => r.getBoundingClientRect().height > 37 || r.scrollWidth > r.clientWidth + 1)) f.push('最近处理行折行或溢出');
      if (innerWidth < 1040 && rows.some((r) => r.innerText.includes('转为新项目'))) f.push('窄窗未收拢行尾操作');
      return [...f, ...fits('[role="dialog"]', '弹窗'), ...fits('[role="dialog"] fieldset', '冲突项'), ...fits('[role="dialog"] > div:last-child button', '弹窗底栏按钮')]; })()`,
  },
  {
    key: "11-quick-regions",
    label: "S11 极速地区名分组头全选替换（地区分组展开 + 预览代号 + 机构内残留提示）",
    async setup() {
      await open("");
      await drop(["/Users/demo/Desktop/合成股权转让协议.docx", "/Users/demo/Desktop/合成估值表.xlsx"]);
      await waitFor(`!!document.querySelector('button[data-select-all="region"]')`, "地区分组头");
      await hideRegionsOnly();
      await waitFor(`!!document.querySelector('button[data-select-all="region"][aria-pressed="true"]')`, "地区名已全选");
      await js(`document.querySelector('section[aria-label="脱敏摘要"] [role="list"]').scrollTop = 1e6`);
      await waitFor(text("机构名里仍有"), "机构内残留提示");
    },
    check: REGION_CHECK,
  },
  {
    key: "12-project-regions",
    label: "S12 项目模式地区名默认保留（展开置底 + 分组头全选）",
    async setup() {
      await projectOpen("project=1");
      await drop(["/Users/demo/Desktop/合成股权转让协议.docx"]);
      await waitFor(`!!document.querySelector('[id="main"] > div:not([hidden]) section[aria-label="脱敏摘要"] [role="group"][aria-label="地区名"]')`, "项目地区分组");
      await js(`document.querySelector('[id="main"] > div:not([hidden]) section[aria-label="脱敏摘要"] [role="list"]').scrollTop = 1e6`);
    },
    check: REGION_CHECK,
  },
  {
    key: "13-settings-regions",
    label: "S13 设置「默认替换地区名」开关（已开启）",
    async setup() {
      await open("regions=1");
      await click('button[aria-label="设置与帮助"]');
      await waitFor(`!!document.querySelector('input[name="maskRegionsByDefault"]')?.checked`, "开关已开启");
      await js(`document.querySelector('input[name="maskRegionsByDefault"]').closest('section').scrollIntoView({ block: "center" })`);
    },
    check: `(() => { const fits = (${FITS}); const f = [];
      const box = document.querySelector('input[name="maskRegionsByDefault"]').closest('section');
      const panel = document.querySelector('aside[aria-label="设置与帮助"]').getBoundingClientRect();
      const r = box.getBoundingClientRect();
      if (r.top < panel.top - 0.5 || r.bottom > panel.bottom + 0.5) f.push('常用分组未完整可见');
      const help = document.querySelector('input[name="maskRegionsByDefault"]').parentElement.querySelector('button[aria-label]');
      if (!help || !help.getAttribute('aria-label').includes('城投债')) f.push('缺少开关悬停说明');
      if (document.querySelector('details[data-advanced]').open) f.push('高级与安全应默认收起');
      const grey = [...box.querySelectorAll('p')].filter((p) => p.innerText.length > 22);
      if (grey.length) f.push('常用分组仍有长段说明');
      return [...f, ...fits('aside[aria-label="设置与帮助"]', '设置抽屉')]; })()`,
  },
  {
    key: "14-region-residue",
    label: "S14 地区与保留机构同含原文时的导出拦截说明",
    async setup() {
      await open("");
      await drop(["/Users/demo/Desktop/合成股权转让协议.docx"]);
      await waitFor(`!!document.querySelector('button[data-select-all="region"]')`, "地区分组头");
      await hideRegionsOnly();
      await decideShort();
      await clickText("一键导出");
      await waitFor(`!!document.querySelector('[aria-label="残留明细"] li')`, "残留明细");
    },
    check: RESIDUE_CHECK,
  },
  {
    key: "15-review",
    label: "S15 导出复查发现未登记疑似词：退回摘要、默认替换、带位置、可一键全改保留",
    async setup() {
      await open("review=1");
      await drop(["/Users/demo/Desktop/合成股权转让协议.docx"]);
      await waitFor(`!!document.querySelector('section[aria-label="脱敏摘要"] [data-row]')`, "摘要");
      await decideShort();
      await clickText("一键导出");
      await waitFor(`!!document.querySelector('[data-review-banner]')`, "复查退回条");
    },
    check: `(() => { const fits = (${FITS}); const f = [];
      if (document.querySelector('[role="dialog"]')) f.push('复查新词不应弹窗');
      const group = document.querySelector('[role="group"][aria-label="复查新发现"]');
      if (!group) f.push('缺少复查新发现分组');
      else {
        const row = group.querySelector('[data-row]');
        if (!row.querySelector('input[type="checkbox"]').checked) f.push('复查新词应默认勾选替换');
        if (!row.innerText.includes('复查新增')) f.push('缺少复查新增徽标');
        if (row.getBoundingClientRect().height > 37 || row.scrollWidth > row.clientWidth + 1) f.push('复查行折行或溢出');
      }
      return [...f, ...fits('[data-review-banner] button', '全改保留'), ...fits('footer[data-gate="actionbar"] button', '底栏按钮')]; })()`,
  },
  {
    key: "16-residue",
    label: "S16 已登记词残留弹窗（按代号聚合、真实词条与上下文、金额不可放行）",
    async setup() {
      await open("residue=1");
      await drop(["/Users/demo/Desktop/合成股权转让协议.docx"]);
      await waitFor(`!!document.querySelector('section[aria-label="脱敏摘要"] [data-row]')`, "摘要");
      await decideShort();
      await clickText("一键导出");
      await waitFor(`!!document.querySelector('[aria-label="残留明细"] li')`, "残留明细");
    },
    check: `(() => { const f = [];
      const boxes = [...document.querySelectorAll('[aria-label="残留明细"] > li input[type="checkbox"]')];
      if (boxes.length !== 2) f.push('应按代号聚合为 2 组，实际 ' + boxes.length);
      if (!boxes.some((b) => !b.disabled) || !boxes.some((b) => b.disabled)) f.push('可放行与不可放行应同时出现');
      if (!document.querySelector('[aria-label="残留明细"] mark')) f.push('缺少上下文高亮');
      return [...f, ...${RESIDUE_CHECK}]; })()`,
  },
  {
    key: "17-workbook",
    label: "S17 Word 内嵌表格三选一 + 普通附件阻断同步处理",
    async setup() {
      await open("");
      await drop(["/Users/demo/Desktop/合成内嵌表附件说明.docx", "/Users/demo/Desktop/合成内嵌表协议.docx"]);
      await waitFor(`!!document.querySelector('footer[data-gate="actionbar"] input[type="radio"]')`, "风险面板");
    },
    check: `(() => { const fits = (${FITS}); const f = [];
      const panel = document.querySelector('footer[data-gate="actionbar"]');
      const items = [...panel.querySelectorAll('li')].filter((l) => l.innerText.includes('内嵌表格'));
      if (items.length !== 2) f.push('应有 2 项内嵌表格');
      const both = items.find((l) => l.innerText.includes('附件说明'));
      const mask = both && [...both.querySelectorAll('label')].find((l) => l.innerText.includes('联动脱敏'));
      if (!mask || !mask.querySelector('input').disabled) f.push('同文件有普通附件时联动脱敏应不可选');
      const solo = items.find((l) => l.innerText.includes('协议'));
      if (!solo || !solo.querySelector('input').checked) f.push('单独的内嵌表格应默认联动脱敏');
      if (!panel.querySelector('[data-auto-clean]')) f.push('自动清理项未折叠为一行');
      return [...f, ...fits('footer[data-gate="actionbar"] li label', '处置选项'), ...fits('footer[data-gate="actionbar"] button', '底栏按钮')]; })()`,
  },
  {
    key: "18-none-exportable",
    label: "S18 全部文件排除时明确提示无可导出文件",
    async setup() {
      await open("");
      await drop(["/Users/demo/Desktop/合成内嵌表附件说明.docx"]);
      await waitFor(`!!document.querySelector('footer[data-gate="actionbar"] input[type="radio"]')`, "风险面板");
      await js(`[...document.querySelectorAll('footer[data-gate="actionbar"] label')].find((l) => l.innerText.includes('排除此文件')).querySelector('input').click()`);
      await waitFor(text("当前没有可导出文件"), "无可导出文件");
    },
    check: `(() => { const f = [];
      const bar = document.querySelector('footer[data-gate="actionbar"]');
      if (bar.querySelector('svg + span') && /未发现/.test(bar.innerText)) f.push('全部排除后仍显示绿勾文案');
      const primary = [...bar.querySelectorAll('button')].find((b) => b.innerText.includes('一键导出'));
      if (!primary || !primary.disabled) f.push('主按钮应禁用');
      return f; })()`,
  },
  {
    key: "19-done-more",
    label: "S19 导出完成页：突出打开文件夹与继续处理，其余收进「更多」",
    async setup() {
      await open("");
      await drop(["/Users/demo/Desktop/合成股权转让协议.docx"]);
      await waitFor(`!!document.querySelector('section[aria-label="脱敏摘要"] [data-row]')`, "摘要");
      await decideShort();
      await clickText("一键导出");
      await waitFor(text("已导出 1 份"), "完成页");
      await js(`document.querySelector('[data-gate="actionbar"] [aria-label="更多"]').click()`);
      await waitFor(`!!document.querySelector('[role="menu"]')`, "更多菜单");
    },
    check: `(() => { const fits = (${FITS}); const f = [];
      const bar = document.querySelector('[data-gate="actionbar"]');
      const labels = [...bar.querySelectorAll('button')].filter((b) => !b.closest('[role="menu"]')).map((b) => b.innerText.trim()).filter(Boolean);
      for (const x of ['并入已有项目', '转为新项目']) if (labels.includes(x)) f.push(x + ' 应收进更多');
      if (!labels.includes('打开文件夹') || !labels.includes('继续处理')) f.push('缺少主动作');
      const menu = document.querySelector('[role="menu"]').innerText;
      if (!menu.includes('并入已有项目') || !menu.includes('转为新项目')) f.push('更多菜单缺项');
      return [...f, ...fits('[role="menu"]', '更多菜单'), ...fits('[data-gate="actionbar"] button', '完成页按钮')]; })()`,
  },
  {
    key: "20-short-bar",
    label: "S20 短简称顶部待办条（极速，底栏只管文件风险；比率 / 定量在底栏）",
    async setup() {
      await open("num=1");
      await drop(["/Users/demo/Desktop/合成募集说明书.docx", "/Users/demo/Desktop/合成估值表.xlsx"]);
      await waitFor(`!!document.querySelector('[id="main"] > div:not([hidden]) [data-short-bar]')`, "待办条");
    },
    check: SHORT_CHECK,
  },
  {
    key: "21-project-columns",
    label: "S21 项目大文档「表格明细」专属抽屉（43 张表直接列出 + 金额 / 比率 / 其他定量数据分组，三类都可勾）",
    async setup() {
      await projectOpen("project=1&num=1&many=1");
      await drop(["/Users/demo/Desktop/合成募集说明书.docx", "/Users/demo/Desktop/合成估值表.xlsx"]);
      const foot = `[...document.querySelectorAll('footer[data-gate="actionbar"]')].find((x) => x.offsetParent)`;
      await waitFor(`!!${foot}.querySelector('[data-numeric-controls]')`, "底栏数值开关");
      await pickNumeric("ratio", "Mask");
      await js(`${foot}.querySelector('[data-numeric-columns-open]').click()`);
      await waitFor(`[...document.querySelectorAll('footer [data-numeric-columns]')].some((e) => e.offsetParent)`, "表格数值列");
      await sleep(600);
    },
    check: `[...(() => { const f = [];
      const box = [...document.querySelectorAll('footer [data-numeric-columns]')].find((e) => e.offsetParent);
      const xl = [...box.querySelectorAll('[data-file]')].find((x) => x.querySelector('[data-table="利润表"]'));
      if (!xl || !xl.querySelector('[data-kind="quantity"]') || !xl.querySelector('[data-kind="ratio"] input:not(:disabled):checked')) f.push('Excel 应分组展示其他定量数据列与可勾选的比率列');
      return f; })(), ...${COLUMNS_CHECK(true)}]`,
  },
  {
    key: "22-merge",
    label: "S22 改词自动合并：轻提示 + 抽屉切到目标词条",
    async setup() {
      await open("merge=1");
      await drop(["/Users/demo/Desktop/合成股权转让协议.docx"]);
      const row = `[...document.querySelectorAll('section[aria-label="脱敏摘要"] [data-row]')].find((r) => r.getAttribute('aria-label').startsWith('范围以'))`;
      await waitFor(`!!${row}`, "误抓词");
      await js(`${row}.querySelector('button[aria-label^="改词"]').click()`);
      await waitFor(`!!document.querySelector('[role="dialog"] input')`, "改词框");
      await setInput('[role="dialog"] input', "云杉零号合成科技有限公司");
      await clickText("保存修改");
      await waitFor(text("已取消误抓词，并合并到已有词条"), "合并提示");
      await waitFor(`document.querySelector('aside[aria-label="上下文对照"] p[title]')?.title === '云杉零号合成科技有限公司'`, "抽屉切换");
    },
    check: `(() => { const fits = (${FITS}); const f = [];
      const cur = document.querySelector('section[aria-label="脱敏摘要"] [data-row][aria-current="true"]');
      if (!cur || !cur.getAttribute('aria-label').startsWith('云杉零号合成科技有限公司')) f.push('焦点行不是合并目标');
      return [...f, ...fits('aside[aria-label="上下文对照"]', '抽屉'), ...fits('footer[data-gate="actionbar"] button', '底栏按钮')]; })()`,
  },  {
    key: "23-quick-bar-numeric",
    label: "S23 极速底栏：左「金额 · 比率 · 其他定量数据 · 表格明细」｜右「输出到 + 一键导出」",
    sizes: BAR_SIZES,
    async setup() {
      await open("num=1");
      await drop(["/Users/demo/Desktop/合成募集说明书.docx", "/Users/demo/Desktop/合成估值表.xlsx"]);
      await waitFor(`[...document.querySelectorAll('footer[data-gate="actionbar"]')].some((x) => x.offsetParent && x.querySelector('[data-numeric-controls]'))`, "底栏数值开关");
    },
    check: ACTIONBAR_CHECK(["amount:遮罩", "ratio:保留", "quantity:保留", "表格明细"], ["原文件夹"]),
  },
  {
    key: "24-project-bar-numeric",
    label: "S24 项目底栏：左「金额 · 比率 · 其他定量数据 · 表格明细」｜右「PDF + 输出到 + 一键导出」（左栏占宽）",
    sizes: BAR_SIZES,
    async setup() {
      await projectOpen("project=1&num=1");
      await drop(["/Users/demo/Desktop/合成募集说明书.docx", "/Users/demo/Desktop/合成估值表.xlsx", "/Users/demo/Desktop/合成年报.pdf"]);
      await waitFor(`[...document.querySelectorAll('footer[data-gate="actionbar"]')].some((x) => x.offsetParent && x.querySelector('[data-numeric-controls]') && x.innerText.includes('提取文字'))`, "底栏数值开关与 PDF");
    },
    check: ACTIONBAR_CHECK(["amount:遮罩", "ratio:保留", "quantity:保留", "表格明细"], ["提取文字", "原文件夹"]),
  },
  {
    key: "25-quick-columns-drawer",
    label: "S25 极速「表格明细」专属抽屉：点开即见勾选框，风险面板不混入",
    sizes: BAR_SIZES,
    async setup() {
      await open("num=1");
      await drop(["/Users/demo/Desktop/合成募集说明书.docx", "/Users/demo/Desktop/合成估值表.xlsx"]);
      const foot = `[...document.querySelectorAll('footer[data-gate="actionbar"]')].find((x) => x.offsetParent)`;
      await waitFor(`!!${foot}?.querySelector('[data-numeric-columns-open]')`, "表格明细");
      await js(`${foot}.querySelector('[data-numeric-columns-open]').click()`);
      await waitFor(`!!${foot}.querySelector('[data-drawer="columns"] [data-table]')`, "表格数值列抽屉");
    },
    check: COLUMNS_CHECK(false),
  },
  {
    key: "26-project-columns-drawer",
    label: "S26 项目「表格明细」专属抽屉（含 PDF 与左栏，风险抽屉自动关闭）",
    sizes: BAR_SIZES,
    async setup() {
      await projectOpen("project=1&num=1");
      await drop(["/Users/demo/Desktop/合成募集说明书.docx", "/Users/demo/Desktop/合成估值表.xlsx", "/Users/demo/Desktop/合成年报.pdf"]);
      const foot = `[...document.querySelectorAll('footer[data-gate="actionbar"]')].find((x) => x.offsetParent)`;
      await waitFor(`!!${foot}?.querySelector('[data-numeric-columns-open]') && ${foot}.innerText.includes('提取文字')`, "表格明细与 PDF");
      // 先开风险抽屉，再点表格明细：风险抽屉必须自动关闭。
      await js(`${foot}.querySelector('button[aria-expanded]').click()`);
      await waitFor(`!!${foot}.querySelector('[data-drawer="risk"]')`, "风险抽屉");
      await js(`${foot}.querySelector('[data-numeric-columns-open]').click()`);
      await waitFor(`!!${foot}.querySelector('[data-drawer="columns"] [data-table]')`, "表格数值列抽屉");
    },
    check: COLUMNS_CHECK(false),
  },
  {
    key: "27-quick-bar-partial",
    label: "S27 极速底栏：随机等比缩放（首次确认）+ 比率部分遮罩 + 其他定量数据部分遮罩，四视口自适应让位零挤出",
    sizes: BAR_SIZES,
    async setup() {
      await open("num=1");
      await drop(["/Users/demo/Desktop/合成募集说明书.docx", "/Users/demo/Desktop/合成估值表.xlsx"]);
      await waitFor(`!!${FOOT}?.querySelector('[data-numeric="quantity"]')`, "底栏三类数值");
      await pickScale();
      await pickNumeric("ratio", "Mask");
      await pickNumeric("quantity", "Mask");
      await uncheck([["word/document.xml#1", "C", "ratio"], ["word/document.xml#1", "D", "quantity"]]);
      await waitFor(`${FOOT}.querySelector('[data-numeric="quantity"]').dataset.state === 'partial'`, "部分遮罩");
    },
    check: `[...${ACTIONBAR_CHECK(["amount:随机等比缩放", "ratio:部分遮罩", "quantity:部分遮罩", "表格明细"], ["原文件夹"])}, ...${TOTAL_CHECK()}]`,
  },
  {
    key: "28-project-bar-partial",
    label: "S28 项目底栏：部分缩放 + 比率遮罩 + 其他定量数据部分遮罩（含 PDF，左栏占宽）",
    sizes: BAR_SIZES,
    async setup() {
      await projectOpen("project=1&num=1");
      await drop(["/Users/demo/Desktop/合成募集说明书.docx", "/Users/demo/Desktop/合成估值表.xlsx", "/Users/demo/Desktop/合成年报.pdf"]);
      await waitFor(`!!${FOOT}?.querySelector('[data-numeric="quantity"]') && ${FOOT}.innerText.includes('提取文字')`, "底栏三类数值与 PDF");
      await pickScale();
      await pickNumeric("ratio", "Mask");
      await pickNumeric("quantity", "Mask");
      await uncheck([["利润表", "C", "amount"], ["利润表", "F", "quantity"]]);
      await waitFor(`${FOOT}.querySelector('[data-numeric="amount"]').dataset.state === 'partial'`, "部分缩放");
    },
    check: `[...${ACTIONBAR_CHECK(["amount:部分缩放", "ratio:遮罩", "quantity:部分遮罩", "表格明细"], ["提取文字", "原文件夹"])}, ...${TOTAL_CHECK()}]`,
  },
  {
    key: "29-summary-groups",
    ai: true,
    label: "S29 摘要全部分组同款吸顶头（数量紧跟名称、最右收起 / 展开，仅低置信默认收起）",
    async setup() {
      await open("ai=1&num=1");
      await drop(["/Users/demo/Desktop/合成股权转让协议.docx"]);
      await waitFor(`!!document.querySelector('[id="main"] > div:not([hidden]) [role="group"][data-group="low"]')`, "低置信分组");
    },
    check: `(() => { const fits = (${FITS}); const f = [];
      const sec = document.querySelector('[id="main"] > div:not([hidden]) section[aria-label="脱敏摘要"]');
      const groups = [...sec.querySelectorAll('[role="group"][data-group]')];
      if (groups.length < 4) f.push('分组太少：' + groups.length);
      for (const g of groups) {
        const head = g.querySelector(':scope > [data-group-head]');
        if (!head) { f.push('分组缺少统一头：' + g.dataset.group); continue; }
        const cs = getComputedStyle(head);
        // 1.5px 边框按设备像素取整（100% 缩放下算出 1px），与普通行的 1px 点线比较线型与颜色。
        if (cs.position !== 'sticky' || parseFloat(cs.borderBottomWidth) < 1 || cs.borderBottomStyle !== 'solid' || !/Songti|serif/i.test(getComputedStyle(head.querySelector('span > span')).fontFamily)) f.push('分组头不是吸顶粗底线宋体：' + g.dataset.group + ' ' + cs.position + ' ' + cs.borderBottomWidth);
        for (const b of head.querySelectorAll('button')) { const r = b.getBoundingClientRect(); if (r.right > innerWidth + 0.5 || b.scrollWidth > b.clientWidth + 1) f.push('分组头按钮横向越界：' + g.dataset.group); }
        const note = ['low', 'public', 'region'].includes(g.dataset.group) ? '默认保留' : '';
        const title = head.firstElementChild.innerText.replace(/\\s/g, '');
        if (title.replace(/（\\d+项）$/, '') !== g.getAttribute('aria-label') + note || !/（\\d+项）$/.test(title)) f.push('分组名称、默认提示或数量不符：' + title);
        const btns = [...head.querySelectorAll('button')].map((b) => b.innerText.trim());
        if (btns.at(-1) !== (g.dataset.group === 'low' ? '展开' : '收起')) f.push('收起 / 展开默认态不对：' + g.dataset.group + ' ' + btns.join('|'));
        if (btns.length !== 2 || !/^(全选|取消全选)$/.test(btns[0])) f.push('分组头应为「全选 / 取消全选」+「展开 / 收起」：' + g.dataset.group + ' ' + btns.join('|'));
        if (head.getBoundingClientRect().height > 33 || head.scrollWidth > head.clientWidth + 1) f.push('分组头折行或溢出：' + g.dataset.group);
      }
      if (sec.querySelector('[data-group="low"] [data-row]')) f.push('低置信应默认收起');
      if (!sec.querySelector('[data-group="region"] [data-row]') || !sec.querySelector('[data-group="public"] [data-row]')) f.push('公共机构与地区名应默认展开');
      return [...f, ...${TOTAL_CHECK()}]; })()`,
  },
  {
    key: "30-settings-recognition",
    label: "S30 设置「识别方式」三档单选卡片（纯本地标注 + 本机推荐 + 8 GB 选增强的行内轻提示 + 对比入口）",
    sizes: SIX_HINTS_SIZES,
    ai: true,
    async setup() {
      await open("ai=1&mem=8&mode=localLarge");
      await click('button[aria-label="设置与帮助"]');
      await waitFor(`!!document.querySelector('[data-recognition] [data-mode="localLarge"] input:checked')`, "识别方式三档卡片");
      await js(`document.querySelector('[data-compare-open]').scrollIntoView({ block: "center" })`);
    },
    check: RECOGNITION_CHECK({ checked: "localLarge", recommended: "localLite", missing: [], lowMemory: true }),
  },
  {
    key: "31-settings-recognition-missing",
    label: "S31 只装轻量：增强置灰「未安装」，切到轻量后卡片与顶栏状态点同步「加载中…」，不改回仅用规则",
    sizes: SIX_HINTS_SIZES,
    ai: true,
    async setup() {
      await open("ai=1&lite=1&slow=1&mode=ruleOnly");
      await click('button[aria-label="设置与帮助"]');
      await waitFor(`!!document.querySelector('[data-recognition] [data-mode="ruleOnly"] input:checked')`, "识别方式三档卡片");
      await js(`document.querySelector('[data-recognition] [data-mode="localLite"] input').click()`);
      await waitFor(`!!document.querySelector('[data-recognition] [data-mode="localLite"] input:checked') && document.querySelector('[data-recognition] [data-mode="localLite"]').innerText.includes('加载中')`, "轻量加载中");
      await waitFor(`innerWidth < 960 || document.querySelector('header [data-engine]').innerText.includes('加载中')`, "顶栏加载中");
      await js(`document.querySelector('[data-compare-open]').scrollIntoView({ block: "center" })`);
    },
    check: RECOGNITION_CHECK({ checked: "localLite", recommended: "localLite", missing: ["localLarge"], lowMemory: false }),
  },
  {
    key: "32-recognition-compare",
    label: "S32 「本地识别模式说明与实测对比」轻弹窗（纯本地承诺 + 三档介绍 + 速度与硬件置顶 + 五大行业对比 + 诚实脚注）",
    sizes: SIX_HINTS_SIZES,
    ai: true,
    async setup() {
      await open("ai=1");
      await click('button[aria-label="设置与帮助"]');
      await waitFor(`!!document.querySelector('[data-compare-open]')`, "对比入口");
      await js(`document.querySelector('[data-compare-open]').click()`);
      await waitFor(`!!document.querySelector('[role="dialog"] [data-compare-table]')`, "对比弹窗");
    },
    check: `(() => { const fits = (${FITS}); const f = [];
      const dlg = document.querySelector('[role="dialog"]');
      if (dlg.querySelector('h2').innerText.trim() !== '本地识别模式说明与实测对比') f.push('弹窗标题不对');
      const privacy = dlg.querySelector('[data-privacy]');
      if (!privacy || !privacy.innerText.includes('100% 本地离线运行，绝不联网，绝不上传任何文档内容。')) f.push('缺少顶部纯本地承诺');
      const table = dlg.querySelector('[data-compare-table]');
      const trs = [...table.querySelectorAll('tbody tr')];
      const rows = trs.map((r, i) => (i === 6 ? r.children[1] : r.firstElementChild).innerText.trim());
      if (rows.length !== 11 || rows[0] !== '联网与上传' || !rows[1].startsWith('扫描速度') || rows[6] !== '债券/城投等') f.push('对比表行序不对：' + rows.join('|'));
      if (trs[6].children[0].innerText.replace(/\\s+/g, '') !== '典型场景测试' || trs[6].children[0].rowSpan !== 5) f.push('典型场景测试纵向合并格不对');
      if (!trs[6].children[3].innerText.replace(/\\s+/g, ' ').includes('漏网人名找回 97%（准确率 96%）')) f.push('均衡识别债券场景未按最新人话刷新');
      if (/\\+\\d+%|纯负|（精 /.test(table.innerText)) f.push('对比表仍有杂乱增幅/纯负/精缩写');
      if (!trs[1].children[2].textContent.includes('千字 ~0.65 秒') || !trs[1].children[3].textContent.includes('千字 ~1.28 秒')) f.push('请同步 Windows 千字实测值');
      if (table.scrollWidth > table.parentElement.clientWidth + 1) f.push('对比表横向溢出');
      for (const c of table.querySelectorAll('th, td')) if (c.scrollWidth > c.clientWidth + 1) { f.push('表格单元格溢出：' + c.innerText.slice(0, 12)); break; }
      const body = dlg.children[1];
      if (body.scrollHeight > body.clientHeight + 1 && !/auto|scroll/.test(getComputedStyle(body).overflowY)) f.push('弹窗内容未在内部滚动');
      if (!/外发前请快速核对可疑词列表。$/.test(dlg.querySelector('[data-compare] > p:last-child').innerText.trim())) f.push('缺少诚实脚注');
      if (/项 ?\\d|内部备注|#\\d{4,5}/.test(dlg.innerText)) f.push('弹窗出现内部备注');
      return [...f, ...fits('[role="dialog"]', '弹窗'), ...fits('[role="dialog"] > div:last-child button', '弹窗底栏按钮')]; })()`,
  },
  {
    key: "33-low-badges-select-all",
    label: "S33 低置信六类提示 + 冲突备选与关联全称说明 + 全部分组头「全选 / 取消全选」",
    sizes: SIX_HINTS_SIZES,
    ai: true,
    async setup() {
      await open("ai=1&sixHints=1");
      await drop(["/Users/demo/Desktop/合成股权转让协议.docx"]);
      await waitFor(`!!document.querySelector('[id="main"] > div:not([hidden]) [role="group"][data-group="low"]')`, "低置信分组");
      await js(`document.querySelector('[id="main"] > div:not([hidden]) [data-group="low"] button[data-group-toggle]').click()`);
      await waitFor(`!!document.querySelector('[id="main"] > div:not([hidden]) [data-group="low"] [data-row]')`, "展开低置信");
      await js(`document.querySelector('[id="main"] > div:not([hidden]) [data-group="low"]').scrollIntoView({ block: "start" })`);
    },
    check: `(() => { const f = [];
      const sec = document.querySelector('[id="main"] > div:not([hidden]) section[aria-label="脱敏摘要"]');
      for (const g of sec.querySelectorAll('[role="group"][data-group]')) {
        const head = g.querySelector(':scope > [data-group-head]');
        const btns = [...head.querySelectorAll('button')].map((b) => b.innerText.trim());
        if (btns.length !== 2 || !/^(全选|取消全选)$/.test(btns[0]) || !/^(展开|收起)$/.test(btns[1])) f.push('分组头按钮不对：' + g.dataset.group + ' ' + btns.join('|'));
        if (head.getBoundingClientRect().height > 33 || head.scrollWidth > head.clientWidth + 1) f.push('分组头折行或溢出：' + g.dataset.group);
      }
      const low = sec.querySelector('[data-group="low"]');
      const tags = new Set([...low.querySelectorAll('[data-row] span[title]')].map((t) => t.innerText.trim()));
      for (const t of ['疑似人名', '疑似机构', '疑似简称', '疑似地址', '疑似证券简称', '疑似公共机构']) if (!tags.has(t)) f.push('低置信缺少类别：' + t);
      const notes = [...low.querySelectorAll('[data-hint-note]')].map((n) => n.innerText.trim());
      if (!notes.includes('可能是人名，勾选后按此范围替换') || !notes.some((n) => n.startsWith('关联：'))) f.push('冲突备选或关联全称缺少说明：' + notes.join('|'));
      if ([...low.querySelectorAll('[data-row] input')].some((i) => i.checked)) f.push('低置信提示不应默认勾选');
      const region = sec.querySelector('[data-group="region"]');
      if (region && region.querySelector('[data-row][aria-label^="合成市财政局，"]')) f.push('疑似公共机构不应在地区名分组');
      for (const r of low.querySelectorAll('[data-row]')) if (r.getBoundingClientRect().height > 37 || r.scrollWidth > r.clientWidth + 1) { f.push('低置信行折行或溢出'); break; }
      return [...f, ...${TOTAL_CHECK()}]; })()`,
  },

  {
    key: "34-drop-entry",
    label: "S34 双模式首页入口：选择文件 / 选择文件夹 / 粘贴文字单行不折行（项目模式）",
    async setup() {
      await projectOpen("project=1");
      await waitFor(text("选择文件夹"), "项目首页");
    },
    check: `(() => { const fits = (${FITS}); const f = [];
      for (const s of document.querySelectorAll('section[aria-label="拖入文件、文件夹或粘贴文字"]')) {
        if (!s.getBoundingClientRect().width) continue;
        const btns = [...s.querySelectorAll('button')];
        if (btns.length < 3) f.push('入口按钮不足三个');
        if (new Set(btns.map((b) => Math.round(b.getBoundingClientRect().top))).size > 1) f.push('入口按钮折行');
        if (btns.some((b) => b.getBoundingClientRect().height > 42)) f.push('入口按钮文字折行');
      }
      return [...f, ...fits('section[aria-label="拖入文件、文件夹或粘贴文字"] button', '入口按钮')]; })()`,
  },
  {
    key: "35-region-confirm",
    label: "S35「一键替换地区」含地名公共机构轻确认弹窗",
    async setup() {
      await open("");
      await drop(["/Users/demo/Desktop/合成股权转让协议.docx"]);
      await waitFor(`!!document.querySelector('button[data-select-all=region]')`, "全选按钮");
      await clickText("全选", "button[data-select-all=region]");
      await waitFor(text("同时替换含这些地名的公共机构？"), "轻确认");
    },
    check: `(() => { const fits = (${FITS}); const f = [];
      const list = document.querySelector('[role="dialog"] ul[aria-label="含对应地名的公共机构"]');
      if (!list || getComputedStyle(list).overflowY !== 'auto') f.push('冲突清单未在内部滚动');
      const box = document.querySelector('[role="dialog"] input[type=checkbox]');
      if (!box?.checked) f.push('联动复选框未默认勾选');
      return [...f, ...fits('[role="dialog"]', '弹窗'), ...fits('[role="dialog"] input[type=checkbox]', '复选框'), ...fits('[role="dialog"] > div:last-child button', '弹窗底栏按钮')]; })()`,
  },
  {
    key: "36-folder-dialog",
    label: "S36 文件夹批量确认与格式筛选弹窗（含展开态跳过原因）",
    async setup() {
      await projectOpen("project=1");
      // 极速模式隐藏在后台也有同名按钮，只点当前可见模式里的。
      await clickText("选择文件夹", '[id="main"] > div:not([hidden]) button');
      await waitFor(text("文件夹批量处理 · 2026尽调底稿"), "文件夹弹窗");
      await clickText("已跳过 4 份文件（点此查看原因）");
      await waitFor(text("快捷方式或链接文件（为防越权读取已跳过）"), "跳过原因");
    },
    check: `(() => { const fits = (${FITS}); const f = [];
      const boxes = document.querySelectorAll('[role="dialog"] fieldset input[type=checkbox]');
      if (boxes.length < 5) f.push('格式筛选不足 5 种：' + boxes.length);
      const list = document.querySelector('[role="dialog"] ul[aria-label="跳过原因"]');
      if (!list || getComputedStyle(list).overflowY !== 'auto') f.push('跳过清单未在内部滚动');
      if ([...list.querySelectorAll('li')].some((l) => l.scrollWidth > l.clientWidth + 1)) f.push('跳过清单行横向溢出');
      return [...f, ...fits('[role="dialog"]', '弹窗'), ...fits('[role="dialog"] > div:last-child button', '弹窗底栏按钮')]; })()`,
  },
  {
    key: "37-review-ppt-csv",
    ai: true,
    label: "S37 多类别可疑词核对区展开态 + PPT/CSV 风险与金额列底栏面板",
    async setup() {
      await open("ai=1&sixHints=1");
      await drop(["/Users/demo/Desktop/合成路演材料.pptx", "/Users/demo/Desktop/合成交易流水.csv"]);
      await waitFor(`!!document.querySelector('[data-group="low"] button[data-group-toggle]')`, "低置信提示");
      await js(`document.querySelector('[data-group="low"] button[data-group-toggle]').click()`);
      await js(`document.querySelector('[data-numeric-columns-open]').click()`);
      await waitFor(`!!document.querySelector('[data-table="CSV"]')`, "CSV 列面板");

    },
    check: `(() => { const fits = (${FITS}); const f = [];
      const bar = document.querySelector('[aria-label="按类别筛选可疑词"]');
      if (!bar || bar.getBoundingClientRect().height > 60) f.push('筛选条缺失或折行过高');
      const rows = [...document.querySelectorAll('[data-group="low"] [data-row]')];

      if (rows.length < 4) f.push('核对区行数不足');
      if (rows.some((r) => r.getBoundingClientRect().height > 37 || r.scrollWidth > r.clientWidth + 1)) f.push('核对区行折行或溢出');
      if (rows.some((r) => r.querySelector('input').checked)) f.push('可疑词不应默认勾选');
      const panel = document.querySelector('footer[data-gate="actionbar"] > div.overflow-y-auto');
      if (!panel || getComputedStyle(panel).overflowY !== 'auto') f.push('底栏面板未内部滚动');
      return [...f, ...fits('footer[data-gate="actionbar"] > div.h-12 button', '底栏按钮')]; })()`,
  },
  {
    key: "38-pack-import",
    label: "S38 加密交接包导入第 2 步同名冲突保护（覆盖本机同名项目已选）",
    async setup() {
      await projectOpen("project=1");
      if (!(await js(`[...document.querySelectorAll('aside[aria-label="项目列表"] button')].some(b => b.textContent === "导入交接包")`))) await js(`document.querySelector('button[aria-label="展开项目列表"]').click()`);
      await clickText("导入交接包", 'aside[aria-label="项目列表"] button');
      await waitFor(text("导入项目加密交接包"), "第 1 步");
      await clickText("选择文件…", '[role="dialog"] button');
      await setInput('[role="dialog"] input[type=password]', "合成交接口令");
      await clickText("解密并核对内容", '[role="dialog"] button');
      await waitFor(text("本机已有同名项目文件夹「合成尽调项目」"), "冲突保护");
      await js(`document.querySelectorAll('[role="dialog"] input[name="pack-strategy"]')[1].click()`);
      await waitFor(text("我已核对，确认用此交接包覆盖本机同名项目"), "覆盖二次确认");
    },
    check: `(() => { const fits = (${FITS});
      return [...fits('[role="dialog"]', '弹窗'), ...fits('[role="dialog"] dl', '交接包摘要'), ...fits('[role="dialog"] > div:last-child button', '弹窗底栏按钮')]; })()`,
  },
  {
    key: "39-folder-done-audit",
    label: "S39 文件夹脱敏完成态（相对路径清单 + 导出核对单）与核对单导出弹窗",
    async setup() {
      await open("");
      await clickText("选择文件夹");
      await waitFor(text("文件夹批量处理 · 2026尽调底稿"), "文件夹弹窗");
      await clickText("扫描 7 份", '[role="dialog"] button');
      await waitFor(`!!document.querySelector('section[aria-label="脱敏摘要"] [data-row]')`, "摘要");
      await clickText("全保留");
      await sleep(300);
      await clickText("一键导出");
      await waitFor(text("已导出 7 份"), "完成态");
      await js(`document.querySelector('[data-gate="actionbar"] [aria-label="更多"]').click()`);
      await clickText("导出核对单");
      await waitFor(text("导出脱敏处理核对单"), "核对单弹窗");
    },
    check: `(() => { const fits = (${FITS}); const f = [];
      const bar = document.querySelector('[data-gate="actionbar"]');
      if ([...bar.querySelectorAll('button')].some((b) => b.getBoundingClientRect().height > 42)) f.push('完成态按钮折行');
      if (bar.scrollWidth > bar.clientWidth + 1) f.push('完成态操作行横向溢出');
      if (!document.body.innerText.includes('01-主协议/')) f.push('缺少相对路径');
      return [...f, ...fits('[data-gate="actionbar"] button', '完成态按钮'), ...fits('[role="dialog"]', '弹窗'), ...fits('[role="dialog"] > div:last-child button', '弹窗底栏按钮')]; })()`,
  },
];

// 四条机械断言：在页面内计算，返回失败原因列表。
const CHECK = `(() => {
  const fails = [];
  const se = document.scrollingElement;
  if (se.scrollHeight > innerHeight || se.scrollWidth > innerWidth) fails.push('外层出现滚动：' + se.scrollWidth + '×' + se.scrollHeight + ' > ' + innerWidth + '×' + innerHeight);
  const header = document.querySelector('header[data-gate="header"]');
  const hr = header.getBoundingClientRect();
  const brand = header.firstElementChild;
  const modes = header.querySelector('[role="tablist"]').getBoundingClientRect();
  const subtitle = [...brand.children].find(e => e.textContent === '本地文档脱敏');
  if (!!subtitle !== (innerWidth >= 1100)) fails.push('副标题应仅在 1100px 起显示');
  if (subtitle && (subtitle.getBoundingClientRect().width <= 0 || getComputedStyle(subtitle).borderLeftWidth !== '1px' || getComputedStyle(subtitle).fontSize !== '12px')) fails.push('副标题或分隔线未正常显示');
  if (brand.getBoundingClientRect().right >= modes.left || Math.abs(modes.left + modes.width / 2 - innerWidth / 2) > 1) fails.push('品牌与模式切换碰撞或模式切换未居中');
  if (hr.height < 43 || hr.height > 45) fails.push('顶栏高度 ' + hr.height.toFixed(1) + 'px');
  for (const c of header.children) {
    const r = c.getBoundingClientRect();
    if (r.width * r.height <= 1) continue;
    if (r.top < hr.top - 0.5 || r.bottom > hr.bottom + 0.5) fails.push('顶栏子控件越界：' + (c.getAttribute('aria-label') || c.textContent.trim().slice(0, 12)));
  }
  const visible = (e) => { const r = e.getBoundingClientRect(); return r.width > 0 && r.height > 0 && !e.closest('[hidden]'); };
  const blocks = [...document.querySelectorAll('[data-gate]')].filter((e) => visible(e) && !e.closest('[data-gate-overlay]'));
  for (let i = 0; i < blocks.length; i++) for (let j = i + 1; j < blocks.length; j++) {
    const a = blocks[i].getBoundingClientRect(), b = blocks[j].getBoundingClientRect();
    const w = Math.min(a.right, b.right) - Math.max(a.left, b.left), h = Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top);
    if (w > 0.5 && h > 0.5) fails.push('区块重叠：' + blocks[i].dataset.gate + ' ∩ ' + blocks[j].dataset.gate + ' = ' + w.toFixed(1) + '×' + h.toFixed(1));
  }
  for (const bar of document.querySelectorAll('[data-gate="actionbar"]')) {
    if (!visible(bar)) continue;
    const r = bar.getBoundingClientRect();
    if (r.bottom > innerHeight + 0.5) fails.push('底部操作栏被裁切：bottom ' + r.bottom.toFixed(1) + ' > ' + innerHeight);
  }
  const jargon = document.body.innerText.match(/BareLabel|MergedLabels|TranslatedLabel|UnknownBracketTag|ScaledAmountInferred|UTF-?(8|16)|NFKC|GBK|\bBOM\b|SessionId|revision|Vault|\bDTO\b|\bIPC\b|legacy_tags|AliasTargetConflict|AllowlistConflict|\bundefined\b|\bnull\b|NaN/);
  if (jargon) fails.push('界面出现工程黑话：' + jargon[0]);
  const tabs = [...header.querySelectorAll('[role="tab"]')].map((t) => t.getBoundingClientRect().height);
  if (tabs.some((h) => h > 30)) fails.push('模式切换折行');
  return { fails, blocks: blocks.map((b) => b.dataset.gate) };
})()`;

await rm(OUT, { recursive: true, force: true });
await mkdir(OUT, { recursive: true });
const results = [];
for (const scene of SCENES.filter((x) => !process.env.ONLY || x.key.includes(process.env.ONLY) || x.label.includes(process.env.ONLY))) {
  for (const [w, h] of scene.sizes ?? SIZES) {
    await cdp("Emulation.setDeviceMetricsOverride", { width: w, height: h, deviceScaleFactor: 1, mobile: false });
    try {
      await scene.setup();
      if (!scene.ai) await waitFor(text("纯规则：人名容易漏识，请核对或划词补录"), "纯规则常驻提醒");
    } catch (e) {
      const name = `${scene.key}_${w}x${h}_setup-failed.png`;
      const { data } = await cdp("Page.captureScreenshot", { format: "png" });
      await writeFile(join(OUT, name), Buffer.from(data, "base64"));
      for (const dsf of SCALES) results.push({ scene: scene.key, label: scene.label, size: `${w}×${h}`, scale: `${Math.round(dsf * 100)}%`, pass: false, fails: [`场景未能进入：${e.message}`], blocks: [], shot: name });
      console.log(`✗ ${scene.key} ${w}×${h}  场景未能进入：${e.message}`);
      continue;
    }
    for (const dsf of SCALES) {
      await cdp("Emulation.setDeviceMetricsOverride", { width: w, height: h, deviceScaleFactor: dsf, mobile: false });
      await sleep(250);
      const base = await js(CHECK);
      const fails = [...base.fails, ...(scene.check ? await js(scene.check) : [])];
      const blocks = base.blocks;
      const name = `${scene.key}_${w}x${h}@${Math.round(dsf * 100)}.png`;
      const { data } = await cdp("Page.captureScreenshot", { format: "png" });
      await writeFile(join(OUT, name), Buffer.from(data, "base64"));
      results.push({ scene: scene.key, label: scene.label, size: `${w}×${h}`, scale: `${Math.round(dsf * 100)}%`, pass: fails.length === 0, fails, blocks, shot: name });
      console.log(`${fails.length ? "✗" : "✓"} ${scene.key} ${w}×${h} @${Math.round(dsf * 100)}%${fails.length ? `  ${fails.join("；")}` : ""}`);
    }
  }
}
await close();

const failed = results.filter((r) => !r.pass);
const lines = [
  "# 素稿多分辨率 × 多 DPI 截图门禁报告",
  "",
  `生成时间：${new Date().toISOString()} · 浏览器：${CHROME.split("/").pop()} 无头 · 模拟后端（合成数据）`,
  "",
  `结果：${results.length - failed.length}/${results.length} 组通过${failed.length ? `，${failed.length} 组失败` : "，全部通过"}`,
  "",
  "| 关键态 | 视口 | 缩放 | 结果 | 截图 |",
  "|---|---|---|---|---|",
  ...results.map((r) => `| ${r.label} | ${r.size} | ${r.scale} | ${r.pass ? "通过" : `失败：${r.fails.join("；")}`} | ${r.shot} |`),
  "",
  ...(errors.length ? ["## 页面报错", "", ...[...new Set(errors)].map((e) => `- ${e}`)] : []),
];
await writeFile(join(OUT, "report.md"), lines.join("\n"));
await writeFile(join(OUT, "report.json"), JSON.stringify({ results, errors: [...new Set(errors)] }, null, 2));
console.log(`\n${results.length - failed.length}/${results.length} 组通过 · 报告 ${join(OUT, "report.md")}`);
if (errors.length) console.log(`页面报错 ${new Set(errors).size} 条，见报告。`);
process.exit(failed.length || errors.length ? 1 : 0);
