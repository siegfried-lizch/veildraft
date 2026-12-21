// 识别方式三档单选卡片与「本地识别模式说明与实测对比」轻弹窗。
// 卡片按用户所选档（recognitionMode）显示，加载期间实际驻留档为规则也不改回；缺模型置灰「未安装」。
import { useState } from "react";
import type { NerEngineStatusDto, QuickSettingsDto, RecognitionModeDto } from "../api/types.ts";
import {
  COMPARE_ENTRY,
  COMPARE_FOOTNOTE,
  COMPARE_HEAD,
  COMPARE_ROWS,
  COMPARE_TITLE,
  LOW_MEMORY_HINT,
  MODES,
  MODE_CARDS,
  MODE_INTROS,
  PRIVACY_PROMISE,
  SCENARIO_GROUP_LABEL,
  SPEED_ROWS,
  cardState,
  installed,
  lowMemory,
  richLines,
  selectedMode,
} from "../lib/recognition.ts";
import { Button, Dialog, Icon } from "../ui/kit.tsx";

export function RecognitionCards({ settings, ner, onPick }: { settings: QuickSettingsDto; ner: NerEngineStatusDto; onPick: (m: RecognitionModeDto) => void }) {
  const [comparing, setComparing] = useState(false);
  const current = selectedMode(settings, ner);
  return (
    <div className="space-y-1">
      <fieldset className="space-y-1" data-recognition>
        <legend className="sr-only">识别方式</legend>
        {MODES.map((m) => {
          const card = MODE_CARDS[m];
          const on = current === m;
          const ok = installed(m, ner);
          const state = cardState(m, current, ner);
          return (
            <label
              key={m}
              data-mode={m}
              className={`flex min-h-[40px] items-center gap-2.5 rounded-sm border px-2.5 py-[3px] ${
                !ok ? "cursor-not-allowed border-dashed border-ink-200 bg-ink-50 text-ink-400" : on ? "cursor-pointer border-seal-600 bg-seal-50/60" : "cursor-pointer border-ink-200 hover:border-ink-500"
              }`}
            >
              <input type="radio" name="recognition" className="h-3.5 w-3.5 shrink-0 accent-ink-800 disabled:cursor-not-allowed" checked={on} disabled={!ok} onChange={() => onPick(m)} />
              <span className="min-w-0 flex-1">
                <span className="flex items-center gap-1.5">
                  <span className={`whitespace-nowrap text-[14px] font-medium leading-[18px] ${!ok ? "text-ink-400" : on ? "text-seal-900" : "text-ink-800"}`}>{card.label}</span>
                  {ok && ner.recommendedMode === m && <CardTag tone="seal">本机推荐</CardTag>}
                  {!ok && <CardTag tone="mute">未安装</CardTag>}
                  {state === "loading" && <CardTag tone="mute">加载中…</CardTag>}
                  {state === "fallback" && (
                    <CardTag tone="amber" title={ner.degradedReason ?? "所选本地模型暂未生效，当前按实际可用档位识别。"}>
                      未生效
                    </CardTag>
                  )}
                </span>
                <span className={`block truncate text-[12px] leading-[16px] ${ok ? "text-ink-500" : "text-ink-400"}`} title={card.line}>
                  {card.line}
                </span>
              </span>
            </label>
          );
        })}
      </fieldset>
      {lowMemory(current, ner) && (
        <p className="text-[12px] leading-4 text-amber-800" role="note" data-low-memory>
          {LOW_MEMORY_HINT}
        </p>
      )}
      <button type="button" onClick={() => setComparing(true)} className="rounded-sm px-0.5 text-[12px] font-medium leading-5 text-seal-800 underline decoration-seal-200 underline-offset-4 hover:decoration-seal-700" data-compare-open>
        {COMPARE_ENTRY}
      </button>
      {comparing && <CompareDialog current={current} onClose={() => setComparing(false)} />}
    </div>
  );
}

function CardTag({ tone, title, children }: { tone: "seal" | "mute" | "amber"; title?: string; children: React.ReactNode }) {
  const cls = tone === "seal" ? "border-seal-200 text-seal-800" : tone === "amber" ? "border-amber-300 bg-amber-50 text-amber-800" : "border-ink-200 text-ink-500";
  return (
    <span title={title} className={`shrink-0 whitespace-nowrap rounded-sm border px-1 text-[11px] leading-[16px] ${cls}`}>
      {children}
    </span>
  );
}

/** `**粗体**` / `<br>` 标记渲染。 */
function Rich({ text }: { text: string }) {
  return (
    <>
      {richLines(text).map((line, i) => (
        <span key={i} className="block">
          {line.map(([t, b], j) => (b ? <b key={j} className="font-semibold text-ink-900">{t}</b> : <span key={j}>{t}</span>))}
        </span>
      ))}
    </>
  );
}

/** 独立轻弹窗：纯本地承诺 → 三档人话介绍 → 速度与硬件置顶的对比表 → 五大行业实测 → 诚实脚注。当前所选档整列淡朱底。 */
export function CompareDialog({ current, onClose }: { current: RecognitionModeDto; onClose: () => void }) {
  const col = MODES.indexOf(current) + 1;
  const rows = COMPARE_ROWS();
  return (
    <Dialog
      title={COMPARE_TITLE}
      width="max-w-4xl"
      onClose={onClose}
      footer={
        <Button variant="primary" data-autofocus onClick={onClose}>
          知道了
        </Button>
      }
    >
      <div className="space-y-4 text-[13px] leading-relaxed text-ink-700" data-compare>
        <div className="flex gap-2.5 border-[1.5px] border-ink-900 bg-seal-50/50 px-3.5 py-2.5" data-privacy>
          <Icon name="wifiOff" className="mt-0.5 h-4 w-4 shrink-0 text-ink-900" />
          <div>
            <p className="text-[14px]">
              <Rich text={PRIVACY_PROMISE[0]} />
            </p>
            <p className="mt-0.5 text-ink-600">{PRIVACY_PROMISE[1]}</p>
          </div>
        </div>
        <ul className="space-y-1.5" data-intros>
          {MODE_INTROS.map((t, i) => (
            <li key={i} className={`border-b border-dotted border-ink-300 pb-1.5 last:border-0 ${i + 1 === col ? "text-ink-800" : ""}`}>
              <Rich text={t} />
            </li>
          ))}
        </ul>
        <table className="w-full table-fixed border-collapse text-[12px] tabular-nums" data-compare-table>
          <colgroup>
            <col className="w-[8%]" />
            <col className="w-[17%]" />
            <col className="w-[19%]" />
            <col className="w-[28%]" />
            <col className="w-[28%]" />
          </colgroup>
          <thead>
            <tr className="border-b-[1.5px] border-ink-900 text-left">
              {COMPARE_HEAD.map((h, i) => (
                <th key={h} scope="col" colSpan={i === 0 ? 2 : undefined} className={`px-2 pb-1.5 pt-1 align-bottom text-[12px] font-semibold text-ink-900 ${i === col ? "bg-seal-50/70" : ""}`}>
                  {h}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {rows.map((r, i) => {
              const isScenario = i >= SPEED_ROWS.length;
              const isFirstScenario = i === SPEED_ROWS.length;
              const isLastRow = i === rows.length - 1;
              return (
                <tr key={i} className={`align-top ${i === SPEED_ROWS.length - 1 ? "border-b-[1.5px] border-ink-900" : isLastRow ? "" : "border-b border-dotted border-ink-300"}`}>
                  {isFirstScenario && (
                    <th scope="rowgroup" rowSpan={rows.length - SPEED_ROWS.length} className="border-r border-ink-200 px-1 py-1.5 text-center align-middle font-semibold text-ink-900">
                      <Rich text={SCENARIO_GROUP_LABEL} />
                    </th>
                  )}
                  {r.map((c, j) => {
                    const Cell = j === 0 ? "th" : "td";
                    return (
                      <Cell key={j} scope={j === 0 ? "row" : undefined} colSpan={j === 0 && !isScenario ? 2 : undefined} className={`px-2 py-1.5 text-left font-normal ${j === col ? "bg-seal-50/70" : ""}`}>
                        <Rich text={c} />
                      </Cell>
                    );
                  })}
                </tr>
              );
            })}
          </tbody>
        </table>
        <p className="text-[12px] text-ink-500">{COMPARE_FOOTNOTE}</p>
      </div>
    </Dialog>
  );
}
