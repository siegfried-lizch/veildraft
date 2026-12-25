// 素稿 · VeilDraft 原生桌面壳：锁死根视口（零外层滚动条）、单行 44px 顶栏【极速｜项目】、彻底去页脚，
// 清除浏览器痕迹，设置与帮助抽屉、公用电脑内存模式关闭拦截。
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api, toCommandError } from "../api/client.ts";
import type { BootstrapDto, CommandError, NerEngineStatusDto, ProjectMutationResult, ProjectSnapshotDto, QuickBatchListItemDto, QuickSettingsDto } from "../api/types.ts";
import { engineStatus } from "../lib/recognition.ts";
import { installShellGuards, keyHint } from "../lib/shell.ts";
import { ProjectMode } from "../project/ProjectMode.tsx";
import { KeyExportDialog } from "../quick/dialogs.tsx";
import { QuickMode } from "../quick/QuickMode.tsx";
import { Button, Checkbox, Dialog, Icon, Spinner, ToastHost, dialogOpen, useToast, useWindowWidth } from "../ui/kit.tsx";
import { DropProvider } from "../work/DropSurface.tsx";
import { Ctx, useApp, type AppContext, type Mode, type ProjectTab } from "./context.tsx";
import { SettingsDrawer } from "./Settings.tsx";

export function App() {
  useEffect(() => installShellGuards(window), []);
  return (
    <ToastHost>
      <DropProvider>
        <Root />
      </DropProvider>
    </ToastHost>
  );
}

function Root() {
  const [boot, setBoot] = useState<BootstrapDto | null>(null);
  const [bootError, setBootError] = useState<CommandError | null>(null);
  const [retrying, setRetrying] = useState(false);
  const load = useCallback(async (retry: boolean) => {
    setRetrying(true);
    try {
      setBoot(await api.bootstrap(retry));
      setBootError(null);
    } catch (e) {
      setBootError(toCommandError(e));
    } finally {
      setRetrying(false);
    }
  }, []);
  useEffect(() => {
    void load(false);
  }, [load]);

  if (!boot && !bootError) {
    return (
      <Blocking icon="shield" title="正在检查本地运行环境">
        <p className="flex items-center gap-2">
          <Spinner /> 正在核对离线处理能力与数据目录，通常只需 1 秒。
        </p>
      </Blocking>
    );
  }
  if (bootError) {
    return (
      <Blocking icon="alert" title={bootError.title} tone="block" actions={<Button variant="primary" busy={retrying} onClick={() => load(true)}>重试检查</Button>}>
        {bootError.message}
      </Blocking>
    );
  }
  if (!boot!.selfCheckPassed) {
    return (
      <Blocking icon="alert" title="本地自检未通过，已暂停使用" tone="block" actions={<Button variant="danger" onClick={() => api.quit()}>退出软件</Button>}>
        内置样例核对失败，为避免损坏您的文件，已禁止读写文档。请重新下载完整安装包，或联系提供安装包的技术人员。
      </Blocking>
    );
  }
  if (boot!.portableError) {
    return (
      <Blocking
        icon="folder"
        title="便携模式目录异常，已停止启动"
        tone="block"
        actions={
          <>
            <Button variant="primary" busy={retrying} onClick={() => load(true)}>
              重试检查
            </Button>
            <Button onClick={() => api.quit()}>退出软件</Button>
          </>
        }
      >
        检测到程序同级存在便携标记文件，但便携标记或同级 data 文件夹被占用、损坏或不是普通文件夹。为防数据误存到电脑其他位置，软件不会自动切换目录。请检查程序文件夹后重试。
      </Blocking>
    );
  }
  return <Workspace boot={boot!} />;
}

function Blocking({
  icon,
  title,
  children,
  actions,
  tone,
}: {
  icon: "shield" | "alert" | "folder";
  title: string;
  children: React.ReactNode;
  actions?: React.ReactNode;
  tone?: "block";
}) {
  return (
    <main className="flex h-full items-center justify-center overflow-hidden bg-ink-50 p-6" data-gate="main">
      <div className={`w-full max-w-lg border-t-[3px] bg-white px-6 pb-6 pt-5 shadow-sm ${tone ? "border-rose-700" : "border-ink-900"}`} role={tone ? "alert" : "status"}>
        <h1 className="flex items-center gap-2 font-serif text-[19px] font-bold tracking-[0.02em] text-ink-900">
          <Icon name={icon} className={`h-5 w-5 ${tone ? "text-rose-700" : "text-ink-500"}`} />
          {title}
        </h1>
        <div className="mt-2 text-[14px] leading-relaxed text-ink-600">{children}</div>
        {actions && <div className="mt-5 flex gap-2">{actions}</div>}
      </div>
    </main>
  );
}

function Workspace({ boot }: { boot: BootstrapDto }) {
  const toast = useToast();
  const [snapshot, setSnapshotState] = useState<ProjectSnapshotDto | null>(null);
  const [mode, setModeState] = useState<Mode>("quick");
  const [projectTab, setProjectTab] = useState<ProjectTab>("work");
  const [session, setSession] = useState(0);
  const [scaleConfirmed, setScaleConfirmed] = useState(false);
  const [scaleAsk, setScaleAsk] = useState<{ resolve: (v: boolean) => void; quick: boolean } | null>(null);
  const [stale, setStale] = useState<CommandError | null>(null);
  const [settings, setSettings] = useState<QuickSettingsDto>(boot.quickSettings);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [quickRevision, setQuickRevision] = useState(0);
  const [handoff, setHandoff] = useState<string[] | null>(null);
  const [ner, setNer] = useState<NerEngineStatusDto>(boot.nerEngine);
  const [closing, setClosing] = useState<QuickBatchListItemDto[] | null>(null);

  const setMode = useCallback((m: Mode) => setModeState(m), []);
  const bumpQuick = useCallback(() => setQuickRevision((n) => n + 1), []);

  const setSnapshot = useCallback((s: ProjectSnapshotDto | null) => {
    // 新建、解锁、导入和锁定均切换会话。交接包另存会保留 ID，覆盖还会保留目录。
    // 普通写入走 applyMutation，只有切换会话才销毁旧的摘要、结果和缩放确认。
    setSnapshotState(s);
    setSession((n) => n + 1);
    setScaleConfirmed(false);
  }, []);

  useEffect(() => {
    // 若壳层仍持有已解锁项目（例如界面重新加载），直接接回会话。
    if (boot.activeProject) api.snapshot().then(setSnapshot, () => undefined);
  }, [boot.activeProject, setSnapshot]);

  // 识别引擎冷启动在后台进行，不挡首屏；准备期间轮询状态。
  useEffect(() => {
    let stopped = false;
    let timer: number | undefined;
    const refresh = async () => {
      const next = await api.nerStatus().catch(() => null);
      if (stopped) return;
      if (next) setNer((prev) => (prev.state === next.state && prev.degradedReason === next.degradedReason && prev.activeMode === next.activeMode && prev.requestedMode === next.requestedMode && prev.engineLabel === next.engineLabel ? prev : next));
      if (next?.state !== "RuleOnlyDegraded") timer = window.setTimeout(refresh, next?.state === "Loading" ? 500 : 3000);
    };
    void refresh();
    return () => { stopped = true; window.clearTimeout(timer); };
    // 切换三档识别模式后重新轮询（旧后端只有 personHints）。
  }, [settings.recognitionMode, settings.personHints]);

  // 公用电脑内存模式：关闭被拦下时弹出关闭提醒（经命令通道送达）。
  useEffect(() => {
    void api
      .watchCloseBlocked(async (e) => {
        if (e.code !== "ERR_QUICK_MEMORY_MODE_KEY_REQUIRED") return;
        const list = await api.quickList().catch(() => null);
        setClosing((list?.batches ?? []).filter((b) => b.memoryOnly && !b.exportedKeyFile));
      })
      .catch(() => undefined);
  }, []);

  // 窗口几何记忆：缩放后防抖保存逻辑位置与宽高。
  useEffect(() => {
    let t = 0;
    const save = () => {
      window.clearTimeout(t);
      t = window.setTimeout(() => {
        const inside = window.screenX >= 0 && window.screenY >= 0 && window.screenX < window.screen.availWidth && window.screenY < window.screen.availHeight;
        if (!inside) return;
        void api.updateSettings({ windowBounds: { x: Math.round(window.screenX), y: Math.round(window.screenY), width: window.innerWidth, height: window.innerHeight, maximized: false } }).catch(() => undefined);
      }, 800);
    };
    window.addEventListener("resize", save);
    return () => {
      window.removeEventListener("resize", save);
      window.clearTimeout(t);
    };
  }, []);

  const lock = useCallback(async () => {
    try {
      await api.lockVault();
    } catch {
      toast("block", "未能确认项目已锁定。请立即退出软件并重新打开。");
      return;
    }
    setSnapshot(null);
    toast("ok", "项目已锁定，内存中的解密数据已清空。");
  }, [setSnapshot, toast]);

  const handleError = useCallback(
    (e: CommandError) => {
      if (e.code === "ERR_VAULT_STALE") {
        setSnapshot(null);
        setStale(e);
      } else if (e.code === "ERR_PROJECT_LOCKED" || e.detail?.sessionLocked === true) {
        setSnapshot(null);
      }
      return e;
    },
    [setSnapshot],
  );

  const applyMutation = useCallback(
    (r: ProjectMutationResult) => {
      setSnapshotState((prev) => (prev?.id === r.snapshot.id && prev.dirName === r.snapshot.dirName && prev.revision <= r.snapshot.revision ? r.snapshot : prev));
      if (r.cleanupWarning) toast("warn", "本次改动已安全保存，但旧备份未清理，下次保存时会自动再试。");
    },
    [toast],
  );

  const ensureScale = useCallback(
    (legal: boolean, quick = false) => {
      // 极速与项目各自记住（极速：quickSettings.scaleWarningAcknowledged；项目：项目快照）；合同类文件每次都提醒。
      if ((quick ? settings.scaleWarningAcknowledged : snapshot?.scaleWarningAcknowledged) && !legal) {
        if (!quick) setScaleConfirmed(true);
        return Promise.resolve(true);
      }
      return new Promise<boolean>((resolve) => setScaleAsk({ resolve, quick }));
    },
    [snapshot?.scaleWarningAcknowledged, settings.scaleWarningAcknowledged],
  );

  const liveBoot = useMemo(() => ({ ...boot, nerEngine: ner }), [boot, ner]);
  const ctx: AppContext = useMemo(
    () => ({
      boot: liveBoot,
      snapshot,
      setSnapshot,
      applyMutation,
      handleError,
      mode,
      setMode,
      projectTab,
      setProjectTab,
      lock,
      ensureScale,
      scaleConfirmed,
      settings,
      setSettings,
      openSettings: () => setSettingsOpen(true),
      quickRevision,
      bumpQuick,
      handoff,
      setHandoff,
    }),
    [liveBoot, snapshot, setSnapshot, applyMutation, handleError, mode, setMode, projectTab, lock, ensureScale, scaleConfirmed, settings, quickRevision, bumpQuick, handoff],
  );

  // 全局快捷键只在窗口获焦时生效，不注册系统级热键。
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!(e.metaKey || e.ctrlKey) || e.altKey || e.shiftKey) return;
      if (e.key === ",") {
        e.preventDefault();
        setSettingsOpen((v) => !v);
        return;
      }
      if (dialogOpen()) return;
      if (e.key === "1" || e.key === "2") {
        e.preventDefault();
        setModeState(e.key === "1" ? "quick" : "project");
      } else if (e.key.toLowerCase() === "l" && snapshot && mode === "project") {
        e.preventDefault();
        void lock();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [lock, snapshot, mode]);

  return (
    <Ctx.Provider value={ctx}>
      <div className="relative flex h-full w-full flex-col overflow-hidden bg-ink-50">
        <a href="#main" className="absolute left-3 top-2 z-50 -translate-y-[300%] rounded-sm border border-ink-900 bg-white px-2 py-1 text-[13px] focus:translate-y-0">
          跳到主要内容
        </a>
        <TopBar ner={ner} />
        {ner.state === "RuleOnlyDegraded" && (
          <p role="status" title={ner.degradedReason} className="shrink-0 border-b border-amber-200 bg-amber-50 px-3 py-1 text-center text-[13px] font-semibold text-amber-900">
            纯规则：人名容易漏识，请核对或划词补录
          </p>
        )}
        <main className="relative min-h-0 flex-1 overflow-hidden" id="main">
          <div className="h-full" hidden={mode !== "quick"}>
            <QuickMode active={mode === "quick"} />
          </div>
          <div className="h-full" hidden={mode !== "project"} key={session}>
            <ProjectMode active={mode === "project"} />
          </div>
          {settingsOpen && <SettingsDrawer onClose={() => setSettingsOpen(false)} />}
        </main>
      </div>
      {stale && (
        <Dialog
          title="项目内容已在别处更新"
          tone="warn"
          onClose={() => setStale(null)}
          footer={
            <Button variant="primary" data-autofocus onClick={() => setStale(null)}>
              重新打开
            </Button>
          }
        >
          <p className="text-[14px] leading-relaxed text-ink-700">检测到该项目文件夹已被另一个窗口或命令行修改，为防覆盖已有代号，本次保存已暂停。请重新解锁打开最新版本后再继续操作。</p>
        </Dialog>
      )}
      {closing && (
        <CloseGuard
          pending={closing}
          onBack={() => {
            setClosing(null);
            setModeState("quick");
          }}
          onRefresh={async () => {
            const list = await api.quickList().catch(() => null);
            const left = (list?.batches ?? []).filter((b) => b.memoryOnly && !b.exportedKeyFile);
            bumpQuick();
            if (!left.length) {
              setClosing(null);
              void api.quit();
            } else setClosing(left);
          }}
        />
      )}
      {scaleAsk && (
        <ScaleDialog
          onCancel={() => {
            scaleAsk.resolve(false);
            setScaleAsk(null);
          }}
          onConfirm={async () => {
            if (scaleAsk.quick) {
              const r = await api.updateSettings({ scaleWarningAcknowledged: true }).catch(() => null);
              setSettings((prev) => (r ? r.settings : { ...prev, scaleWarningAcknowledged: true }));
            } else {
              await api.acknowledgeScale().catch(() => undefined);
              setSnapshotState((prev) => prev && { ...prev, scaleWarningAcknowledged: true });
              setScaleConfirmed(true);
            }
            scaleAsk.resolve(true);
            setScaleAsk(null);
          }}
        />
      )}
    </Ctx.Provider>
  );
}

/** 单行 44px 原生顶栏：品牌 + 【极速｜项目】分段控件 + 状态点 / 内存模式微标 / 设置。 */
function TopBar({ ner }: { ner: NerEngineStatusDto }) {
  const { mode, setMode, snapshot, settings, boot, openSettings } = useCtx();
  const width = useWindowWidth();
  const [status, setStatus] = useState(false);
  const statusRef = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!status) return;
    const close = (e: MouseEvent) => !statusRef.current?.contains(e.target as Node) && setStatus(false);
    const esc = (e: KeyboardEvent) => e.key === "Escape" && setStatus(false);
    window.addEventListener("mousedown", close);
    window.addEventListener("keydown", esc);
    return () => {
      window.removeEventListener("mousedown", close);
      window.removeEventListener("keydown", esc);
    };
  }, [status]);
  const storage = boot.storageMode === "Portable" ? "程序同级目录（data 文件夹）" : "本机应用目录";
  // 状态点显示当前实际驻留档（加载中 / 轻量 / 增强 / 仅用规则），降级时转琥珀并带原因。
  const { dot, short, tip } = engineStatus(ner);
  const tabs: Array<{ key: Mode; label: string }> = [
    { key: "quick", label: "极速" },
    { key: "project", label: "项目" },
  ];
  return (
    <header className="relative z-40 flex h-[44px] shrink-0 flex-nowrap items-center justify-between gap-3 whitespace-nowrap border-b-[1.5px] border-ink-900 bg-ink-50 px-3" data-gate="header">
      <div className="flex min-w-0 items-center gap-2">
        <span className="flex h-[22px] w-[22px] shrink-0 -rotate-[4deg] items-center justify-center rounded-[3px] bg-seal-700 font-serif text-[14px] font-bold leading-none text-white shadow-[inset_0_0_0_1.5px_rgb(255_253_248/0.5)]" aria-hidden="true">
          素
        </span>
        <span className="font-serif text-[16px] font-bold tracking-[0.14em] text-ink-900">素稿</span>
        {width >= 960 && <span className="font-serif text-[13px] italic text-ink-500">VeilDraft</span>}
        {width >= 1100 && <span className="border-l border-ink-200 pl-2 text-[12px] tracking-[0.06em] text-ink-500">本地文档脱敏</span>}
      </div>
      <div role="tablist" aria-label="处理模式" className="absolute left-1/2 flex h-[28px] -translate-x-1/2 flex-nowrap items-stretch rounded-sm border border-ink-900 bg-white">
        {tabs.map((t, i) => (
          <button
            key={t.key}
            type="button"
            role="tab"
            aria-selected={mode === t.key}
            tabIndex={mode === t.key ? 0 : -1}
            title={keyHint(`Ctrl+${i + 1}`)}
            onClick={() => setMode(t.key)}
            onKeyDown={(e) => {
              if (e.key === "ArrowLeft" || e.key === "ArrowRight") {
                e.preventDefault();
                const next = tabs[(i + 1) % 2].key;
                setMode(next);
                (e.currentTarget.parentElement?.children[(i + 1) % 2] as HTMLElement | undefined)?.focus();
              }
            }}
            className={`relative flex items-center px-5 text-[13px] font-medium tracking-[0.2em] ${mode === t.key ? "bg-ink-900 text-ink-50" : "text-ink-700 hover:bg-ink-100 hover:text-ink-900"}`}
          >
            {t.label}
            {t.key === "project" && snapshot && <span className="absolute right-2 top-1/2 h-1.5 w-1.5 -translate-y-1/2 rounded-full bg-emerald-500" role="img" aria-label="已解锁项目" />}
          </button>
        ))}
      </div>
      <div className="flex shrink-0 items-center gap-1">
        <div className="relative" ref={statusRef}>
          <button type="button" onClick={() => setStatus((v) => !v)} aria-label={tip} title={`${tip}\n数据位置：${storage}`} aria-expanded={status} className="flex h-8 min-w-8 items-center justify-center gap-1.5 rounded-md px-2 hover:bg-ink-100" data-engine={ner.activeMode ?? ner.state}>
            <span className={`h-2.5 w-2.5 shrink-0 rounded-full ${dot}`} />
            {width >= 960 && <span className="text-[12px] text-ink-600">{short}</span>}
          </button>
          {status && (
            <div role="status" className="absolute right-0 top-9 z-50 w-72 whitespace-normal rounded-lg border border-ink-200 bg-white p-3 text-[13px] leading-relaxed text-ink-700 shadow-xl">
              <p className="flex items-center gap-2 font-semibold text-ink-900">
                <Icon name="wifiOff" className="h-4 w-4 text-emerald-700" />
                纯离线运行，不连接任何网络
              </p>
              <p className="mt-1.5">识别方式：{ner.engineLabel}{ner.state === "Loading" ? "（可直接拖入文件排队）" : ""}</p>
              {ner.degradedReason && <p className="mt-0.5 text-amber-800">{ner.degradedReason}</p>}
              <p className="mt-0.5">数据位置：{storage}</p>
            </div>
          )}
        </div>
        {settings.memoryOnlyMode && (
          <button type="button" onClick={openSettings} title="公用电脑内存模式已开启：临时记录不写入磁盘，关闭软件即销毁" className="h-6 rounded-sm bg-amber-100 px-2 text-[12px] font-medium text-amber-900 ring-1 ring-inset ring-amber-300 hover:bg-amber-200">
            内存模式
          </button>
        )}
        <button type="button" onClick={openSettings} aria-label="设置与帮助" title={`设置与帮助（${keyHint("Ctrl+,")}）`} className="flex h-8 w-8 items-center justify-center rounded-md text-ink-600 hover:bg-ink-100">
          <Icon name="settings" className="h-[18px] w-[18px]" />
        </button>
      </div>
    </header>
  );
}

function useCtx() {
  return useApp();
}

/** 公用电脑内存模式关闭拦截：禁止点遮罩或 Esc 跳过，默认焦点在安全项「导出钥匙」。 */
function CloseGuard({ pending, onBack, onRefresh }: { pending: QuickBatchListItemDto[]; onBack: () => void; onRefresh: () => Promise<void> }) {
  const toast = useToast();
  const [exporting, setExporting] = useState<QuickBatchListItemDto | null>(null);
  const [busy, setBusy] = useState(false);
  if (exporting) {
    return (
      <KeyExportDialog
        batch={exporting}
        dismissible={false}
        onClose={() => setExporting(null)}
        onDone={() => {
          setExporting(null);
          void onRefresh();
        }}
      />
    );
  }
  return (
    <Dialog
      title={`关闭后将无法还原这 ${pending.length} 批临时文件`}
      dismissible={false}
      tone="danger"
      footer={
        <>
          <Button variant="primary" icon="key" data-autofocus disabled={!pending.length} onClick={() => setExporting(pending[0])}>
            导出钥匙
          </Button>
          <Button onClick={onBack}>转为项目</Button>
          <Button
            variant="dangerOutline"
            busy={busy}
            onClick={async () => {
              setBusy(true);
              try {
                const r = await api.quickClearAll("MemoryOnly");
                if (r.failedCount) {
                  toast("block", `有 ${r.failedCount} 批临时记录未能清空，已停止退出，请重试。`);
                  return;
                }
                await api.quit();
              } catch (e) {
                toast("block", toCommandError(e).message);
              } finally {
                setBusy(false);
              }
            }}
          >
            销毁并退出
          </Button>
        </>
      }
    >
      <p className="text-[14px] leading-relaxed text-ink-700">您正处于「公用电脑内存模式」，以下极速批次尚未落盘。关闭软件后对照表会立即彻底清空，改完回传的文件将无法还原。</p>
      <ul className="mt-3 divide-y divide-ink-100 rounded-lg border border-ink-200">
        {pending.map((b) => (
          <li key={b.batchId} className="flex h-9 items-center gap-2 px-3 text-[13px]">
            <span className="font-mono font-semibold text-ink-700">#{b.shortCode}</span>
            <span className="min-w-0 flex-1 truncate text-ink-800">{b.displayTitle}</span>
          </li>
        ))}
      </ul>
    </Dialog>
  );
}

function ScaleDialog({ onCancel, onConfirm }: { onCancel: () => void; onConfirm: () => Promise<void> }) {
  const [agree, setAgree] = useState(false);
  const [busy, setBusy] = useState(false);
  return (
    <Dialog
      title="开启「随机等比缩放」前请先了解安全边界"
      dismissible={false}
      tone="warn"
      width="max-w-2xl"
      footer={
        <>
          <Button variant="primary" data-autofocus onClick={onCancel}>
            改用遮罩
          </Button>
          <Button
            disabled={!agree}
            busy={busy}
            onClick={async () => {
              setBusy(true);
              await onConfirm();
            }}
          >
            开启缩放
          </Button>
        </>
      }
    >
      <div className="space-y-4 text-[15px] leading-relaxed text-ink-700">
        <section>
          <h3 className="font-serif text-[15px] font-bold text-ink-900">它防什么、不防什么</h3>
          <p className="mt-1">
            随机等比缩放会用一个大于 1 的随机倍数统一放大金额，能隐藏真实的绝对规模，并让对方或 AI 正常验算财务比例和表格公式。但它不会隐藏各项目之间的比例关系——如果对方已经知道其中某一项的真实金额，就能算出倍数并反推其他数字。
          </p>
        </section>
        <section>
          <h3 className="font-serif text-[15px] font-bold text-ink-900">已为您加上三道保护</h3>
          <ul className="mt-1 list-disc space-y-1 pl-5">
            <li>本批所有文件共用同一个随机倍数，下次新批次自动更换，避免跨批比对；</li>
            <li>已自动识别“每股面值 1.00 元”“注册资本”等公开基准数字，强制改为遮罩，不参与缩放；</li>
            <li>全程使用精确十进制计算，未改动的数字回传后可无损还原；对方新增或改动过的数字会标黄提醒您复核。</li>
          </ul>
        </section>
        <section>
          <h3 className="font-serif text-[15px] font-bold text-ink-900">使用建议</h3>
          <p className="mt-1">如果对方只需改文字不需要算比例，建议点「改用遮罩」，保密性更高。</p>
        </section>
        <div className="rounded-xl border border-amber-200 bg-amber-50/70 px-3">
          <Checkbox checked={agree} onChange={setAgree}>
            我已了解缩放风险
          </Checkbox>
        </div>
      </div>
    </Dialog>
  );
}
