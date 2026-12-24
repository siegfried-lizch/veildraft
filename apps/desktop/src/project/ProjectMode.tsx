// 项目模式：与极速模式共享 44px 顶栏；左侧 220px 项目栏（窄窗收起为抽屉），
// 右侧为空态 / 内嵌解锁面板 / 已解锁项目（38px 子栏 + 处理 · 词表 · 记录）。
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api } from "../api/client.ts";
import type { CommandError, ProjectListItemDto } from "../api/types.ts";
import { useApp, type ProjectTab } from "../app/context.tsx";
import { formatTime } from "../lib/logic.ts";
import { RecordsTab, TermsTab } from "../pages/Records.tsx";
import { Button, ErrorNotice, Icon, Spinner, Tabs, useToast, useWindowWidth } from "../ui/kit.tsx";
import { HistoryDialog, ProjectForm, UnlockPanel } from "./dialogs.tsx";
import { ExportPackDialog, ImportPackDialog } from "./PackDialogs.tsx";
import { ProjectWork } from "./ProjectWork.tsx";
import { IMPORT_PACK_EVENT, keyHint } from "../lib/shell.ts";
import { fileExt } from "../lib/logic.ts";
import { useDropTarget } from "../work/DropSurface.tsx";

const NARROW = 1000;

export function ProjectMode({ active }: { active: boolean }) {
  const { snapshot, setSnapshot, setMode, setProjectTab, projectTab, lock } = useApp();
  const toast = useToast();
  const [items, setItems] = useState<ProjectListItemDto[] | null>(null);
  const [error, setError] = useState<CommandError | null>(null);
  const [selected, setSelected] = useState<string | null>(snapshot?.dirName ?? null);
  const [query, setQuery] = useState("");
  const [creating, setCreating] = useState(false);
  const [history, setHistory] = useState(false);
  const [packOut, setPackOut] = useState(false);
  /** 导入交接包：true 为空白第 1 步，字符串为拖入的交接包路径。 */
  const [packIn, setPackIn] = useState<string | true | null>(null);
  const [drawer, setDrawer] = useState(false);
  const narrow = useWindowWidth() < NARROW;
  const listRef = useRef<HTMLUListElement>(null);

  const refresh = useCallback(async () => {
    try {
      setItems((await api.listProjects()).projects);
      setError(null);
    } catch (e) {
      setError(e as CommandError);
      setItems([]);
    }
  }, []);
  useEffect(() => {
    if (active) void refresh();
  }, [refresh, active, snapshot?.id]);
  useEffect(() => {
    if (snapshot) setSelected(snapshot.dirName);
  }, [snapshot]);
  useEffect(() => {
    if (!selected && items?.length) setSelected(items.find((i) => i.isActive)?.dirName ?? items[0].dirName);
  }, [items, selected]);

  // 「处理」页拖入 .veildraft-pack 时转交到这里；未打开项目时项目栏本身也接收拖入的交接包。
  useEffect(() => {
    const onPack = (e: Event) => setPackIn(String((e as CustomEvent<string>).detail));
    window.addEventListener(IMPORT_PACK_EVENT, onPack);
    return () => window.removeEventListener(IMPORT_PACK_EVENT, onPack);
  }, []);
  useDropTarget(active && snapshot?.dirName !== selected && !packIn && !creating ? (paths) => {
    const pack = paths.find((p) => fileExt(p) === "veildraft-pack");
    if (pack) setPackIn(pack);
    else toast("warn", "请先新建或解锁一个项目，再拖入要处理的文件；交接包（.veildraft-pack）可直接拖入导入。");
  } : null);

  const shown = useMemo(() => (items ?? []).filter((p) => !query.trim() || p.dirName.toLowerCase().includes(query.trim().toLowerCase())), [items, query]);
  const item = items?.find((p) => p.dirName === selected) ?? null;
  const open = !!snapshot && snapshot.dirName === selected;

  const sidebar = (
    <aside
      aria-label="项目列表"
      data-gate={narrow ? undefined : "sidebar"}
      data-gate-overlay={narrow ? true : undefined}
      className={`flex w-[220px] shrink-0 flex-col border-r border-ink-200 bg-white ${narrow ? "absolute inset-y-0 left-0 z-30 shadow-xl" : ""}`}
    >
      <div className="flex shrink-0 flex-col gap-1.5 border-b border-ink-100 p-2">
        <Button size="sm" icon="plus" onClick={() => setCreating(true)}>
          新建项目
        </Button>
        <Button size="sm" icon="key" onClick={() => setPackIn(true)} title="导入同事发来的加密交接包（.veildraft-pack）">
          导入交接包
        </Button>
        <span className="relative">
          <Icon name="search" className="pointer-events-none absolute left-2 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-ink-400" />
          <input value={query} onChange={(e) => setQuery(e.target.value)} placeholder="搜索项目…" aria-label="搜索项目" className="h-8 w-full rounded-md border border-ink-300 pl-7 pr-2 text-[13px] placeholder:text-ink-500" />
        </span>
      </div>
      {items === null ? (
        <p className="flex items-center gap-2 p-3 text-[13px] text-ink-500">
          <Spinner /> 正在读取本机项目…
        </p>
      ) : (
        <ul ref={listRef} className="min-h-0 flex-1 overflow-y-auto py-1" aria-label="本机项目（↑↓ 移动，Enter 打开）">
          {shown.length === 0 && <li className="px-3 py-2 text-[13px] text-ink-500">{query ? "没有匹配的项目。" : "还没有项目。"}</li>}
          {shown.map((p, i) => {
            const isOpen = snapshot?.dirName === p.dirName;
            return (
              <li key={p.dirName}>
                <button
                  type="button"
                  onClick={() => {
                    setSelected(p.dirName);
                    setDrawer(false);
                  }}
                  onKeyDown={(e) => {
                    if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
                    e.preventDefault();
                    const all = Array.from(listRef.current?.querySelectorAll<HTMLElement>("button") ?? []);
                    all[Math.max(0, Math.min(all.length - 1, i + (e.key === "ArrowDown" ? 1 : -1)))]?.focus();
                  }}
                  aria-current={selected === p.dirName ? "true" : undefined}
                  title={`${p.dirName}\n上次保存：${formatTime(p.updatedAt)}`}
                  className={`flex h-9 w-full items-center gap-2 px-3 text-left text-[13px] ${selected === p.dirName ? "bg-seal-50 font-semibold text-ink-900" : "text-ink-800 hover:bg-ink-50"}`}
                >
                  <Icon name={isOpen ? "unlock" : "lock"} className={`h-4 w-4 shrink-0 ${isOpen ? "text-seal-700" : "text-ink-400"}`} />
                  <span className="min-w-0 flex-1 truncate font-medium">{p.dirName}</span>
                  {p.hasRememberedPassword && <Icon name="key" className="h-3.5 w-3.5 shrink-0 text-sky-600" />}
                  {(!p.hasMasterKey || !p.hasProjectFile) && <Icon name="alert" className="h-3.5 w-3.5 shrink-0 text-amber-600" />}
                </button>
              </li>
            );
          })}
        </ul>
      )}
    </aside>
  );

  let main: React.ReactNode;
  if (error) {
    main = (
      <div className="p-4" data-gate="main">
        <ErrorNotice
          error={error}
          actions={
            <>
              <Button size="sm" onClick={() => void refresh()}>
                重新扫描
              </Button>
              <Button size="sm" onClick={() => api.openInFileManager("DataDir").catch(() => undefined)}>
                打开数据目录
              </Button>
            </>
          }
        />
      </div>
    );
  } else if (items && items.length === 0) {
    main = (
      <div className="flex h-full items-center justify-center p-4" data-gate="main">
        <section className="w-full max-w-[440px] border-t-[3px] border-ink-900 bg-white p-6 text-center shadow-sm">
          <h2 className="font-serif text-[17px] font-bold tracking-[0.04em] text-ink-900">还没有加密项目</h2>
          <p className="mt-1.5 text-[13px] leading-relaxed text-ink-600">需要长期共用同一套代号、处理 PDF、跨电脑安全迁移或使用金额随机等比缩放时，可以建一个独立加密项目。</p>
          <div className="mt-4 flex justify-center gap-2">
            <Button variant="primary" icon="plus" onClick={() => setCreating(true)}>
              新建项目
            </Button>
            <Button icon="key" onClick={() => setPackIn(true)}>
              导入交接包
            </Button>
            <Button onClick={() => setMode("quick")}>返回极速模式</Button>
          </div>
        </section>
      </div>
    );
  } else if (open && snapshot) {
    main = (
      <div className="flex h-full min-h-0 flex-col">
        <div className="flex h-[38px] shrink-0 flex-nowrap items-center gap-3 border-b border-ink-200 bg-white px-3" data-gate="subbar">
          {narrow && <DrawerToggle onClick={() => setDrawer((v) => !v)} />}
          <p className="min-w-0 max-w-[30%] truncate font-serif text-[15px] font-bold tracking-[0.04em] text-ink-900" title={snapshot.name}>
            {snapshot.name}
          </p>
          <Tabs<ProjectTab>
            label="项目页签"
            size="sm"
            value={projectTab}
            onChange={setProjectTab}
            items={[
              { key: "work", label: "处理" },
              { key: "terms", label: "词表" },
              { key: "records", label: "记录" },
            ]}
          />
          <span className="flex-1" />
          <Button size="sm" variant="ghost" icon="key" onClick={() => setPackOut(true)} title="导出加密交接包，发给同组同事换机继续脱敏与还原">
            交接包
          </Button>
          <button type="button" onClick={() => setHistory(true)} title="历史备份（保留最近 10 版）" aria-label="历史备份" className="flex h-7 w-7 items-center justify-center rounded-md text-ink-500 hover:bg-ink-100">
            <Icon name="history" className="h-4 w-4" />
          </button>
          <Button size="sm" icon="lock" onClick={() => void lock()} title={`锁定后立即清空内存中的解密数据（${keyHint("Ctrl+L")}）`}>
            锁定
          </Button>
        </div>
        <div className="min-h-0 flex-1">
          {projectTab === "work" ? <ProjectWork key={snapshot.id} active={active} /> : projectTab === "terms" ? <TermsTab /> : <RecordsTab />}
        </div>
      </div>
    );
  } else if (item) {
    main = (
      <div className="relative flex h-full flex-col">
        {narrow && (
          <div className="flex h-[38px] shrink-0 items-center gap-2 border-b border-ink-200 bg-white px-3">
            <DrawerToggle onClick={() => setDrawer((v) => !v)} />
            <span className="text-[13px] text-ink-600">项目列表</span>
          </div>
        )}
        <div className="flex min-h-0 flex-1 items-start justify-center overflow-y-auto p-4 pt-[8vh]" data-gate="main">
          <UnlockPanel key={item.dirName} item={item} onChanged={() => void refresh()} />
        </div>
      </div>
    );
  } else {
    main = (
      <p className="flex items-center gap-2 p-4 text-[13px] text-ink-500">
        <Spinner /> 正在读取本机项目…
      </p>
    );
  }

  return (
    <div className="relative flex h-full min-h-0">
      {(!narrow || drawer) && (items?.length ?? 1) > 0 && sidebar}
      {narrow && drawer && <div className="absolute inset-0 z-20 bg-ink-900/10" onClick={() => setDrawer(false)} aria-hidden="true" />}
      <div className="min-h-0 min-w-0 flex-1">
        {main}
      </div>
      {creating && (
        <ProjectForm
          title="新建项目"
          existing={(items ?? []).map((i) => i.dirName)}
          submitLabel="创建项目"
          onSubmit={(req) => api.createVault(req)}
          onClose={() => setCreating(false)}
          onDone={(r) => {
            setSnapshot(r.snapshot);
            if (r.rememberWarning) toast("warn", "项目已创建，但本机记住口令失败；下次请手动输入主口令解锁。");
            setCreating(false);
            setProjectTab("work");
            void refresh();
          }}
        />
      )}
      {history && snapshot && <HistoryDialog dirName={snapshot.dirName} onClose={() => setHistory(false)} />}
      {packOut && snapshot && <ExportPackDialog dirName={snapshot.dirName} name={snapshot.name} onClose={() => setPackOut(false)} />}
      {packIn && (
        <ImportPackDialog
          existing={(items ?? []).map((i) => i.dirName)}
          initialPath={packIn === true ? undefined : packIn}
          onClose={() => setPackIn(null)}
          onDone={(r, name) => {
            setPackIn(null);
            setSnapshot(r.snapshot);
            setSelected(r.snapshot.dirName);
            setProjectTab("work");
            if (r.appliedStrategy === "OverwriteExisting") toast("ok", `已用交接包更新项目「${r.snapshot.name || name}」，更新前版本已保存在历史备份中。`);
            else toast(r.rememberWarning ? "warn" : "ok", r.rememberWarning ? "已导入交接包，但本机记住口令失败；下次请手动输入主口令解锁。" : `已导入交接包并打开项目「${r.snapshot.name || name}」。`);
            if (r.cleanupWarning) toast("warn", "项目已更新，部分旧版本文件暂时被占用，下次打开时会再清理。");
            void refresh();
          }}
        />
      )}
    </div>
  );
}

function DrawerToggle({ onClick }: { onClick: () => void }) {
  return (
    <button type="button" onClick={onClick} aria-label="展开项目列表" title="项目列表" className="flex h-7 w-7 shrink-0 items-center justify-center rounded-md text-ink-600 hover:bg-ink-100">
      <Icon name="menu" className="h-4 w-4" />
    </button>
  );
}
