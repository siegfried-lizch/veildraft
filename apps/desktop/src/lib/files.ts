// 入口格式与文件夹批量的纯界面逻辑：格式判定、跳过原因人话、
// 格式筛选与相对目录展示。不读文件、不做安全判断，最终以本地处理组件的核验为准。
import type { CommandError, FolderSkipReason, ScanFolderResponse, SupportedFormat } from "../api/types.ts";
import { baseName, fileExt, formatSize } from "./logic.ts";

/** 两种模式都能直接处理的格式；PDF 只在项目模式处理。 */
export const QUICK_FORMATS = ["docx", "xlsx", "pptx", "csv", "txt", "md"];
export const PROJECT_FORMATS = [...QUICK_FORMATS, "pdf"];
const LEGACY_PPT = ["ppt", "pptm"];
const LEGACY = ["doc", "xls", "docm", "xlsm", "xlsb", ...LEGACY_PPT];
/** 常见的普通文件扩展名：拖入时带这些扩展名的路径按文件处理，其余（含无扩展名）交给文件夹扫描判定。 */
const PLAIN = [...PROJECT_FORMATS, ...LEGACY, "png", "jpg", "jpeg", "gif", "bmp", "tif", "tiff", "heic", "webp", "zip", "rar", "7z", "gz", "tar", "exe", "msi", "dmg", "app", "lnk", "url", "vdkey", "veildraft-pack", "json", "xml", "html", "htm", "rtf", "odt", "ods", "odp", "wps", "et", "dps", "key", "pages", "numbers", "mp3", "mp4", "mov", "wav", "eml", "msg"];

/** 拖入的路径里是否可能含文件夹（原生拖放只给路径，交给文件夹扫描判定）。 */
export const mayBeFolder = (paths: string[]) => paths.some((p) => !PLAIN.includes(fileExt(p)));

/** 入口格式拦截：全部不支持时给出整段说明，旧版或带宏的演示文稿单独说明。 */
export function unsupportedError(paths: string[]): CommandError {
  if (paths.every((p) => LEGACY_PPT.includes(fileExt(p)))) {
    return {
      code: "ERR_UNSUPPORTED_FORMAT",
      title: "不支持旧版或带宏的演示文稿",
      message: "旧版 .ppt 和带宏的 .pptm 格式容易隐藏底稿痕迹且无法精确保留排版。请先在 PowerPoint 或 WPS 中将其「另存为」.pptx 后再拖入处理。",
      retryable: false,
    };
  }
  return {
    code: "ERR_UNSUPPORTED_FORMAT",
    title: "这些文件格式暂不支持",
    message: `${paths.map(baseName).join("、")}：当前支持 .docx、.xlsx、.pptx、.csv、.txt、.md 和文字版 .pdf；旧版 .doc/.xls/.ppt 或带宏文件请先另存为标准格式。若是从邮件或聊天窗口拖出的附件，请先保存到桌面再拖入。`,
    retryable: false,
  };
}

export const SKIP_LABEL: Record<FolderSkipReason, string> = {
  LegacyFormat: "旧版或带宏格式，请先另存为标准格式",
  UnsupportedFormat: "暂不支持此文件格式",
  QuickModePdfSkipped: "极速模式暂不支持 PDF，请切到项目模式",
  SymbolicLink: "快捷方式或链接文件（为防越权读取已跳过）",
  FileTooLarge: "文件超过单份 128 MB 上限",
  DepthExceeded: "目录层级超过 16 层上限",
  PermissionDenied: "没有读取权限",
  SystemOrTempFile: "系统临时或隐藏文件（已自动忽略）",
};

export type FormatGroup = "docx" | "xlsx" | "pptx" | "csv" | "text" | "pdf";
export const FORMAT_GROUPS: Array<{ key: FormatGroup; label: string; formats: SupportedFormat[] }> = [
  { key: "docx", label: "Word", formats: ["docx"] },
  { key: "xlsx", label: "Excel", formats: ["xlsx"] },
  { key: "pptx", label: "PPT (.pptx)", formats: ["pptx"] },
  { key: "csv", label: "表格 (.csv)", formats: ["csv"] },
  { key: "text", label: "纯文本", formats: ["txt", "md"] },
  { key: "pdf", label: "文字版 PDF", formats: ["pdf"] },
];

/** 扫描到的格式分组与数量（只列非空组）。 */
export function formatGroups(scan: Pick<ScanFolderResponse, "files">): Array<{ key: FormatGroup; label: string; n: number; bytes: number }> {
  return FORMAT_GROUPS.map((g) => {
    const files = scan.files.filter((f) => g.formats.includes(f.format));
    return { key: g.key, label: g.label, n: files.length, bytes: files.reduce((s, f) => s + f.sizeBytes, 0) };
  }).filter((g) => g.n > 0);
}

/** 勾选格式后的待处理文件（按相对路径排序）。 */
export function pickedFiles(scan: Pick<ScanFolderResponse, "files">, on: Set<FormatGroup>) {
  const formats = new Set(FORMAT_GROUPS.filter((g) => on.has(g.key)).flatMap((g) => g.formats));
  return scan.files.filter((f) => formats.has(f.format)).sort((a, b) => a.relativePath.localeCompare(b.relativePath, "zh-CN"));
}

/** 「24 份 · 约 12.4 MB」 */
export const countLine = (files: Array<{ sizeBytes: number }>) => `${files.length} 份 · ${formatSize(files.reduce((s, f) => s + f.sizeBytes, 0))}`;

/** 相对路径里的子目录部分（含末尾 /），根目录下的文件为空串。 */
export function relDir(relativePath?: string): string {
  if (!relativePath) return "";
  const i = relativePath.lastIndexOf("/");
  return i < 0 ? "" : relativePath.slice(0, i + 1);
}

/** 按原相对目录导出时的默认新根目录名（只作悬停预览；真实名称由本地处理组件不覆盖地创建）。 */
export const siblingName = (root: string, suffix: "脱敏" | "还原") => `${baseName(root.replace(/[\\/]+$/, ""))}_${suffix}`;

/** 超出单批上限的人话说明。 */
export function batchLimitText(files: Array<{ sizeBytes: number }>, limits: ScanFolderResponse["limits"]): string {
  const mb = Math.round(files.reduce((s, f) => s + f.sizeBytes, 0) / 1024 / 1024);
  return `单批最多处理 ${limits.maxFiles} 份文件且总大小不超过 ${Math.round(limits.maxTotalBytes / 1024 / 1024)} MB（当前选中 ${files.length} 份，约 ${mb} MB）。请按子文件夹分批处理，或在筛选区取消部分格式后重试。`;
}
