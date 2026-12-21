// 单独运行的界面回归。只提取未导出的生产函数和事件处理器，不在业务入口开测试后门。
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import ts from "typescript";
import { build } from "esbuild";
import * as quick from "../src/lib/quick.ts";
import { riskSummary } from "../src/lib/risks.ts";
import { startHarness } from "./cdp.mjs";

function source(path) {
  const file = ts.createSourceFile(path, readFileSync(new URL("../src/" + path, import.meta.url), "utf8"), ts.ScriptTarget.Latest, true);
  return (match) => {
    const hits = [];
    function visit(n) {
      if (match(n)) hits.push(n);
      ts.forEachChild(n, visit);
    }
    visit(file);
    assert.equal(hits.length, 1, path + " 测试需唯一定位生产逻辑，重构后请同步测试入口");
    return hits[0];
  };
}
function execute(node, bindings = {}) {
  const js = ts.transpile("const probe = (" + node.getText().replace(/^export\s+/, "") + ");", { target: ts.ScriptTarget.ES2022 }, "probe.ts");
  return Function(...Object.keys(bindings), js + "\nreturn probe;")(...Object.values(bindings));
}
const project = source("project/ProjectWork.tsx");
const fast = source("quick/QuickMode.tsx");
const variable = (name) => project(n => ts.isVariableDeclaration(n) && n.name.getText() === name).initializer;

test("fig1 项目保留后端冲突标题", () => {
  const translate = execute(project(n => ts.isFunctionDeclaration(n) && n.name?.text === "projectExportError"));
  const e = {code:"ERR_CONFLICT",title:"简称有多个全称",message:"请核对全称"};
  assert.equal(translate(e).title, e.title);
});
for (const broken of [false, true]) {
  test("fig3 " + (broken ? "全部损坏" : "全部排除"), () => {
    const result = riskSummary([{fileId:"a",risks:[],blockingError:broken ? {} : null}], broken ? {} : {a:{olePolicy:"ExcludeFile"}});
    assert.notEqual(result.tone,"ok",result.text);
    assert.ok(result.blockCount);
  });
}
test("fig5 未登记候选不能只剩灰色放行框", () => {
  const file = source("work/ResidueDialog.tsx");
  const disabled = file(n => ts.isJsxAttribute(n) && n.name.text === "disabled" && n.parent.parent.tagName.getText() === "input");
  const h = {entityId:null,matchedTag:"[待核对·org]",fromBlocklist:false};
  const hits = execute(file(n => ts.isFunctionDeclaration(n) && n.name?.text === "residueHits"))({code:"ERR_RESIDUE_DETECTED",detail:{hits:[h]}});
  // 不能靠允许放行未知项解决，未知项必须退回候选。
  assert.ok(!hits?.length, "未知项落入弹窗，disabled=" + execute(disabled.initializer.expression,{h}));
});
test("m08 极速黑名单不可取消", () => {
  const c = {source:"GlobalBlocklist",candidateId:"b",original:"合成强制替换",suggestedKind:"Sensitive",defaultSelected:true};
  const row = quick.rowFromCandidate(c);
  if (row.checkable !== false) assert.deepEqual(quick.exportSelection([c],[],{b:false}).excludedOriginals,[]);
});
// 起摘要行由扫描会话的 MaskPlan 生成：同一词条按计划结构喂入，count 即本批命中样本数。
function projectRows(confirmed,fromBlocklist,count) {
  const sample = {fileId:"f0",fileName:"合成.docx",location:"正文",snippet:"星屿",source:"rule",original:"星屿",previewTag:"[公司A简称]"};
  const term = {original:"星屿",form:"Short",previewTag:"[公司A简称]",selected:confirmed||fromBlocklist,confirmed,mandatory:fromBlocklist,samples:Array(count).fill(sample)};
  const plan = {planVersion:1,entities:[{entityId:"1",kind:"Company",full:"星屿零号示例公司",terms:[term]}]};
  // 重构后 base = useMemo(()=>summaryRows(...))，返回 {rows, lowRows}；取 .rows 数组。
  const base = execute(variable("base").arguments[0],{
    ...quick,plan,scan:{candidates:[]},kept:new Set(),ctx:{counts:new Map()}
  })();
  return base.rows ?? base;
}
test("m08 项目黑名单不可取消", () => {
  const [row] = projectRows(true,true,1);
  let mp = {update:()=>Promise.resolve()};
  // toggle 直接检查 checkable，checkable===false 则提前返回，不调 setExcluded。
  execute(variable("toggle"), {mp,setKept:fn=>fn(new Set()),toast:()=>{},handleError:e=>e,toCommandError:e=>e,errorAction:()=>""})(row,false);
  assert.ok(row.checkable === false, "黑名单必替行 checkable 应为 false");
});
for (const [name, find] of [["极速",fast],["项目",project]]) {
  test("m09 " + name + "放行第二个代号时保留第一个", () => {
    const callback = find(n => ts.isJsxAttribute(n) && n.name.text === "onRelease" && n.parent.parent.tagName.getText() === "ResidueDialog");
    let allowed = [],sent;
    for (const tag of ["[公司A]","[公司B]"]) {
      execute(callback.initializer.expression, {allowed,setAllowed:v=>allowed=typeof v==="function"?v(allowed):v,
        setError:()=>{},run:x=>sent=x.allow??x})([tag]);
    }
    assert.deepEqual(sent,["[公司A]","[公司B]"]);
  });
}
test("m10 零命中历史短简称不锁导出", () => {
  // pendingShort = rows.filter(r => r.unconfirmed && !r.decided)；直接用 quick.summaryRows 验证。
  const rows = (count) => projectRows(false,false,count);
  assert.equal(rows(1).filter(r => r.unconfirmed && !r.decided).length, 1);
  assert.equal(rows(0).filter(r => r.unconfirmed && !r.decided).length, 0);
});

test("m10 全文划词后切换文件清除补录选区", async () => {
  const {outputFiles} = await build({
    stdin:{loader:"tsx",resolveDir:new URL("../src/", import.meta.url).pathname,contents:`
      import {createRoot} from "react-dom/client";
      import {FullTextView} from "./work/FullTextView";
      const files=["甲","乙"].map(fileId=>({fileId,fileName:fileId}));
      const load=async ({fileId="甲"})=>({files,fileId,fileName:fileId,totalBlocks:1,
        blocks:[{blockIndex:0,text:fileId+"方合成",location:"正文",highlights:[],searchMatches:[]}]});
      createRoot(document.body).render(<FullTextView version={0} overlay={{}} load={load}/>);
    `},jsx:"automatic",bundle:true,write:false,define:{"process.env.NODE_ENV":'"production"'}
  });
  const h = await startHarness();
  try {
    await h.js(outputFiles[0].text + "\ntrue");
    await h.waitFor("!!document.querySelector('[data-text]')", "甲文件");
    await h.js("window.getSelection().selectAllChildren(document.querySelector('[data-text]'))");
    const picked = "document.querySelector('[aria-live=polite] b')?.textContent === '甲方合成'";
    await h.waitFor(picked,"甲文件补录选区");
    await h.js("const s=document.querySelector('select[aria-label=切换文件]');s.value='乙';s.dispatchEvent(new Event('change',{bubbles:true}))");
    await h.waitFor("document.querySelector('[data-text]').textContent === '乙方合成'","乙文件");
    assert.equal(await h.js(picked),false,"乙文件仍显示甲文件的补录词");
  } finally { await h.close(); }
});
