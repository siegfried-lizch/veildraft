// 导出前风险逐项处置面板（双模式共用），纯逻辑见 lib/risks.ts。
// 每项只给「短标题 + 2–3 个短选项」；软件自动清理、无需选择的项折叠为一行。
import type { RiskAction, FileMaskPolicyDto, InspectedFileDto } from "../api/types.ts";
import { AUTO_CLEAN, excluded, olePolicy, workbookChoice, workbookPolicy, type Policies, type WorkbookChoice } from "../lib/risks.ts";

function Choice({ name, checked, onChange, disabled, title, children }: { name: string; checked: boolean; onChange: () => void; disabled?: boolean; title?: string; children: React.ReactNode }) {
  return (
    <label title={title} className={`flex items-center gap-1.5 whitespace-nowrap text-[13px] ${disabled ? "cursor-not-allowed text-ink-400" : "cursor-pointer text-ink-700"}`}>
      <input type="radio" name={name} checked={checked} disabled={disabled} onChange={onChange} className="h-3.5 w-3.5 accent-ink-800" />
      {children}
    </label>
  );
}

const CLEAN_LABEL: Record<string, string> = {
  HiddenContentCleaned: "作者与属性",
  ExcelFormulaCacheS1: "公式旧结果",
  PublicAnchorForcedMask: "公开基准金额",
};

export function RiskPanel({ files, policies, setPolicy, onRemove }: { files: InspectedFileDto[]; policies: Policies; setPolicy: (fileId: string, p: Partial<FileMaskPolicyDto>) => void; onRemove?: (f: InspectedFileDto) => void }) {
  const live = files.filter((f) => !f.blockingError);
  const items = live.flatMap((f) => f.risks.filter((r) => !AUTO_CLEAN.has(r.category)).map((r) => ({ f, r })));
  const clean = [...new Set(live.flatMap((f) => (excluded(policies[f.fileId]) ? [] : f.risks.filter((r) => AUTO_CLEAN.has(r.category)).map((r) => CLEAN_LABEL[r.category]))))];
  if (!items.length && !clean.length)
    return (
      <p className="text-[13px] text-ink-600" data-risk-panel>
        未发现批注、修订或内嵌附件。
      </p>
    );
  return (
    <ul className="space-y-1.5" data-risk-panel>
      {items.map(({ f, r }) => {
        const p = policies[f.fileId];
        const name = `${r.riskId}-c`;
        const set = (x: Partial<FileMaskPolicyDto>) => setPolicy(f.fileId, x);
        const hasOle = f.risks.some((x) => x.category === "EmbeddedOle");
        const hasBooks = f.risks.some((x) => x.category === "WordEmbeddedWorkbooks");
        const out = excluded(p);
        let title = "";
        let body: React.ReactNode = null;
        let open = false;
        switch (r.category) {
          case "WordRevisionsAndComments":
            title = `修订批注 ${r.count} 处`;
            body = (
              <>
                <Choice name={name} checked={p?.revisionPolicy === "MaskRevisionsKeepTrack"} onChange={() => set({ revisionPolicy: "MaskRevisionsKeepTrack" })} title="保留修订痕迹，内容一并脱敏并去掉作者">
                  保留并脱敏
                </Choice>
                <Choice name={name} checked={p?.revisionPolicy === "StripRevisionsAndAuthors"} onChange={() => set({ revisionPolicy: "StripRevisionsAndAuthors" })}>
                  接受并清除
                </Choice>
              </>
            );
            break;
          case "ImagesPresent":
            title = `图片 ${r.count} 张`;
            body = (
              <>
                <Choice name={name} checked={p?.imagePolicy !== "KeepImagesConfirmed"} onChange={() => set({ imagePolicy: "RemoveAllImages" })} title="软件无法识别图片里的文字">
                  移除图片
                </Choice>
                <Choice name={name} checked={p?.imagePolicy === "KeepImagesConfirmed"} onChange={() => set({ imagePolicy: "KeepImagesConfirmed" })} title="确认图片里没有敏感信息">
                  保留图片
                </Choice>
              </>
            );
            break;
          case "WordEmbeddedWorkbooks": {
            const c = workbookChoice(p);
            const pick = (v: WorkbookChoice) => set(workbookPolicy(v, hasOle));
            title = `内嵌表格 ${r.count} 个`;
            body = (
              <>
                <Choice name={name} checked={c === "Mask"} disabled={hasOle} onChange={() => pick("Mask")} title={hasOle ? "同一文件还有普通内嵌附件，只能一并剥离或排除" : "表格内容按本批代号联动脱敏，保留表格与图表"}>
                  联动脱敏
                </Choice>
                <Choice name={name} checked={c === "Strip"} onChange={() => pick("Strip")} title="剥离全部内嵌附件，图表只保留画面">
                  剥离附件
                </Choice>
                <Choice name={name} checked={c === "Exclude"} onChange={() => pick("Exclude")}>
                  排除此文件
                </Choice>
              </>
            );
            break;
          }
          case "EmbeddedOle":
            open = !p?.olePolicy;
            title = `内嵌附件 ${r.count} 个`;
            body = (
              <>
                <Choice name={name} checked={p?.olePolicy === "StripEmbeddedOle"} onChange={() => set(olePolicy("Strip", hasBooks))} title="附件可能带出未脱敏的原数据">
                  剥离附件
                </Choice>
                <Choice name={name} checked={out} onChange={() => set(olePolicy("Exclude", hasBooks))}>
                  排除此文件
                </Choice>
              </>
            );
            break;
          case "PptNotesAndComments": {
            const notes = Number(r.metadata?.notesCount ?? 0);
            const comments = Number(r.metadata?.commentsCount ?? 0);
            const parts = [notes ? `${notes} 页演讲者备注` : "", comments ? `${comments} 条批注` : ""].filter(Boolean).join("、");
            title = `含 ${parts || `${r.count} 处演讲者备注或批注`}，导出时将同步脱敏${comments ? "并清除批注作者" : ""}`;
            break;
          }
          case "PptChartCacheCleaned":
            title = `含 ${r.count} 处图表缓存数据，导出时将同步清理或更新，避免图表底层残留原文`;
            break;
          case "PptEmbeddedWorkbooks": {
            const chosen = p?.pptEmbeddedWorkbookPolicy;
            const stripAll = p?.olePolicy === "StripEmbeddedOle";
            open = !chosen;
            title = `含 ${r.count} 个图表或页面内嵌表格，里面可能保存着未脱敏的完整原数据`;
            const label: Partial<Record<RiskAction, string>> = {
              MaskEmbeddedWorkbooks: "联动脱敏内嵌表格并保留图表数据（推荐）",
              StripEmbeddedOle: "剥离全部内嵌表格后导出",
              ExcludeFile: "排除此文件",
            };
            body = (
              <>
                {r.availableActions
                  .filter((a) => label[a])
                  .map((a) => (
                    <Choice key={a} name={name} checked={chosen === a} disabled={a === "MaskEmbeddedWorkbooks" && stripAll} onChange={() => set({ pptEmbeddedWorkbookPolicy: a as FileMaskPolicyDto["pptEmbeddedWorkbookPolicy"] })}>
                      {label[a]}
                    </Choice>
                  ))}
                {stripAll && <span className="text-[12px] text-ink-500">其余内嵌附件已选剥离，内嵌表格随之一并剥离。</span>}
              </>
            );
            break;
          }
          case "CsvFormulaInjectionGuard":
            if (r.severity === "Info") {
              title = `已对 ${r.count} 处以符号开头的单元格做表格安全边界核对，导出不会破坏原列结构。`;
              break;
            }
            open = !out;
            title = `含 ${r.count} 处以 = + - @ 开头的单元格，表格软件打开时可能被当作公式执行，为保证表格公式安全已暂停导出此文件`;
            body = (
              <Choice name={name} checked={out} onChange={() => set({ olePolicy: "ExcludeFile" })}>
                排除此文件
              </Choice>
            );
            break;
          case "ExistingTokenCollision":
            open = true;
            title = "原文已含代号";
            body = onRemove ? (
              <button type="button" className="text-[13px] font-medium text-rose-800 underline-offset-2 hover:underline" title={`位置：${r.locations.slice(0, 3).join("、")}。直接脱敏会让回传还原串位`} onClick={() => onRemove(f)}>
                移出此文件
              </button>
            ) : null;
            break;
        }
        return (
          <li key={r.riskId} className={`flex min-h-9 flex-wrap items-center gap-x-4 gap-y-1 border px-2.5 py-1.5 ${open ? "border-rose-200 bg-rose-50/60" : "border-ink-200 bg-white"} ${out && !open ? "opacity-60" : ""}`}>
            <p className="flex min-w-0 flex-wrap items-baseline gap-1.5 text-[13px]" title={f.fileName}>
              <span className="max-w-[160px] truncate text-ink-500">{f.fileName}</span>
              <span className="font-medium text-ink-900">{title}</span>
            </p>
            {body && <div className="flex flex-wrap gap-x-4 gap-y-1">{body}</div>}
          </li>
        );
      })}
      {clean.length > 0 && (
        <li className="flex h-8 items-center gap-1.5 px-2.5 text-[13px] text-ink-600" data-auto-clean>
          <span className="font-medium text-ink-700">自动清理</span>
          <span className="min-w-0 truncate">{clean.join("、")}</span>
        </li>
      )}
    </ul>
  );
}
