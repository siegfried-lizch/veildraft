import { createContext, useContext } from "react";
import type { BootstrapDto, CommandError, ProjectMutationResult, ProjectSnapshotDto, QuickSettingsDto } from "../api/types.ts";

export type Mode = "quick" | "project";
export type ProjectTab = "work" | "terms" | "records";

export interface AppContext {
  boot: BootstrapDto;
  snapshot: ProjectSnapshotDto | null;
  setSnapshot: (s: ProjectSnapshotDto | null) => void;
  /** 写操作回执：更新快照并提示旧备份未清理的非阻断告警。 */
  applyMutation: (r: ProjectMutationResult) => void;
  /** 统一处理会话类错误：项目被别处更新或已锁定时清空界面上的敏感状态。返回同一错误供页面展示。 */
  handleError: (e: CommandError) => CommandError;
  mode: Mode;
  setMode: (m: Mode) => void;
  projectTab: ProjectTab;
  setProjectTab: (t: ProjectTab) => void;
  lock: () => Promise<void>;
  /** 选择随机等比缩放前的风险确认（确认后按模式持久记住，合同类文件每次都提醒）。返回 true 表示本批可用缩放。quick 为极速模式。 */
  ensureScale: (legal: boolean, quick?: boolean) => Promise<boolean>;
  scaleConfirmed: boolean;
  settings: QuickSettingsDto;
  setSettings: (s: QuickSettingsDto) => void;
  openSettings: () => void;
  /** 极速记录变化（导出、导入钥匙、转项目、清空）后递增，最近处理列表据此刷新。 */
  quickRevision: number;
  bumpQuick: () => void;
  /** 极速模式转交给项目模式处理的文件（PDF 或无匹配记录的回传件），项目解锁后自动开始识别。 */
  handoff: string[] | null;
  setHandoff: (paths: string[] | null) => void;
}

export const Ctx = createContext<AppContext | null>(null);

export function useApp(): AppContext {
  const v = useContext(Ctx);
  if (!v) throw new Error("AppContext missing");
  return v;
}

export function useProject() {
  const app = useApp();
  if (!app.snapshot) throw new Error("project locked");
  return { ...app, snapshot: app.snapshot };
}
