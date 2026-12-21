// 纯界面逻辑：输入校验提示、词条筛选与文案标签。不做任何脱敏判断。
import type {
  AliasDto,
  AmountMode,
  EntityDto,
  EntityKind,
  GlobalRulesDto,
  InspectedFileDto,
  OperationDto,
} from "../api/types.ts";

export const KIND_LABEL: Record<EntityKind, string> = {
  Company: "公司",
  Organization: "机构",
  Person: "人员",
  Identifier: "标识",
  Address: "地址",
  Region: "地区",
  Sensitive: "敏感词",
};

/** 摘要补录（全文划词、手动补充、修改词条）可选的类别；地区只在本批勾选时替换。 */
export const PICK_KINDS: EntityKind[] = ["Company", "Organization", "Person", "Identifier", "Address", "Region", "Sensitive"];
/** 项目词表登记与批量导入的类别：地区按批次勾选，不进常驻词表。 */
export const VAULT_KINDS: EntityKind[] = ["Company", "Organization", "Person", "Identifier", "Address", "Sensitive"];

export const FORM_LABEL: Record<AliasDto["form"], string> = {
  Full: "全称",
  Short: "简称",
  English: "英文名",
  EnglishShort: "英文简称",
  Former: "曾用名",
  Role: "角色（不替换）",
};

export const MODE_LABEL: Record<AmountMode, string> = {
  Pass: "放行",
  Mask: "遮罩",
  Scale: "随机等比缩放（已生成随机倍数）",
};

export const OPERATION_LABEL: Record<OperationDto["type"], string> = {
  Created: "新建项目",
  RulesUpdated: "更新规则",
  Added: "新增词条",
  AliasAdded: "补充别称",
  Confirmed: "确认短简称",
  Retired: "停用词条",
  Exported: "脱敏导出",
  Restored: "回传还原",
};

/** 由项目名生成可用的文件夹名：去掉路径与系统保留字符，限长 40。 */
export function suggestDirName(name: string): string {
  const cleaned = name
    .replace(/[\\/:*?"<>|\u0000-\u001f]/g, "")
    .replace(/\s+/g, " ")
    .trim()
    .replace(/\.+$/, "");
  return Array.from(cleaned).slice(0, 40).join("").trim();
}

export function dirNameProblem(dir: string, existing: string[]): string | null {
  if (!dir.trim()) return "请输入项目文件夹名称。";
  if (dir.startsWith(".") || Array.from(dir).length > 80) return "文件夹名称不能以点开头，也不能超过 80 个字符。";
  if (dir !== dir.trim() || /[\\/:*?"<>|\u0000-\u001f]/.test(dir) || dir.endsWith(".")) {
    return "文件夹名称不能包含 \\ / : * ? \" < > | 等字符，也不能以点结尾。";
  }
  if (existing.includes(dir)) return "已有同名项目文件夹，请换一个名称。";
  return null;
}

export function passwordProblem(password: string, confirm: string): string | null {
  if (!password.trim()) return "请设置主口令，不能只输入空格。";
  if (password.trim().toUpperCase().startsWith("AGE-SECRET-KEY-")) {
    return "这里请设置日常使用的主口令，不要把恢复码填作主口令。";
  }
  if (password !== confirm) return "两次输入的主口令不一致，请重新核对。";
  return null;
}

/** 恢复码按 8 字符分组显示，便于逐段抄写；复制时仍用原文。 */
export function groupRecoveryCode(code: string): string[] {
  const body = code.replace(/^AGE-SECRET-KEY-/, "");
  const groups: string[] = ["AGE-SECRET-KEY-"];
  for (let i = 0; i < body.length; i += 8) groups.push(body.slice(i, i + 8));
  return groups;
}

function fold(s: string): string {
  return s.normalize("NFKC").replace(/\s+/g, "");
}

/** 与核心一致的提示性检查，只用于在保存前给出带词条的人话提示；最终以核心校验为准。 */
export function rulesProblem(rules: GlobalRulesDto, roles: string[]): string | null {
  const all = [...rules.allow, ...rules.block];
  if (all.some((w) => !fold(w) || /[\u0000-\u001f\u007f]/.test(w))) {
    return "存在空白或无效字符的词条，请检查后重试。";
  }
  const allow = new Set(rules.allow.map(fold));
  const both = rules.block.find((w) => allow.has(fold(w)));
  if (both) return `“${both}”同时出现在白名单和黑名单里，请去掉其中一边后再保存。`;
  const roleSet = new Set(roles.map(fold));
  const role = rules.block.find((w) => roleSet.has(fold(w)));
  if (role) return `“${role}”属于合同通用角色词，不能放进黑名单，请删除该条后再保存。`;
  const seen = new Set<string>();
  for (const w of all) {
    if (seen.has(fold(w))) return `“${w}”重复出现（含全角半角差异），请只保留一条。`;
    seen.add(fold(w));
  }
  return null;
}

export function parseLines(text: string): string[] {
  return text
    .split(/\r?\n/)
    .map((s) => s.trim())
    .filter(Boolean);
}

export function primaryTag(e: EntityDto): string {
  return e.aliases[0]?.tag ?? "";
}

export type EntityFilter = "All" | "Review" | EntityKind;

export function applyFilter(entities: EntityDto[], f: EntityFilter, query = ""): EntityDto[] {
  const q = fold(query).toLowerCase();
  return entities.filter((e) => {
    if (f === "Review" && !e.aliases.some((a) => !a.confirmed && !a.allowed && a.tag)) return false;
    if (f !== "All" && f !== "Review" && e.kind !== f) return false;
    if (!q) return true;
    return e.aliases.some((a) => fold(a.original).toLowerCase().includes(q) || (a.tag ?? "").toLowerCase().includes(q));
  });
}

export function isLegalDocument(files: InspectedFileDto[]): boolean {
  return files.some((f) => !f.blockingError && f.recommendedAmountMode === "Mask" && f.format !== "xlsx");
}

export function formatTime(at: number): string {
  if (!at) return "—";
  const d = new Date(at * 1000);
  const p = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())} ${p(d.getHours())}:${p(d.getMinutes())}`;
}

export function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}

export function fileExt(path: string): string {
  const m = /\.([^./\\]+)$/.exec(path);
  return m ? m[1].toLowerCase() : "";
}

export function baseName(path: string): string {
  return path.split(/[\\/]/).pop() ?? path;
}

/** 原生下拉默认按最长选项撑宽；底栏寸土寸金，按当前选中项收窄（汉字 1em、其他约 0.62em，另加左右内边距、自绘箭头与边框）。 */
export function selectWidth(label: string): string {
  const em = [...label].reduce((n, c) => n + (c.codePointAt(0)! >= 0x2e80 ? 1 : 0.62), 0);
  // 内边距与箭头位置由 --select-pad 控制：底栏最紧一档（app.css data-fit~="5"）收到 28px。
  return `calc(${Math.round(em * 100) / 100}em + var(--select-pad, 36px))`;
}
