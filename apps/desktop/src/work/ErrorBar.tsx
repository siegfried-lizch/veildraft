// 摘要页的导出报错条：原样显示后端标题与说明，按 lib/errors.ts 给出唯一的下一步按钮。
import type { CommandError } from "../api/types.ts";
import { ACTION_LABEL, conflictLine, errorAction, type ErrorAction } from "../lib/errors.ts";
import { Button, ErrorNotice } from "../ui/kit.tsx";

export function ErrorBar({ error, on }: { error: CommandError; on: Partial<Record<ErrorAction, () => void>> & { dismiss: () => void } }) {
  const action = errorAction(error);
  const run = on[action];
  const line = conflictLine(error);
  return (
    <div className="shrink-0 border-t border-ink-200 bg-white px-3 py-2" data-error-action={action}>
      <ErrorNotice
        error={line ? { ...error, message: `${error.message}（${line}）` } : error}
        actions={
          <>
            {run && action !== "dismiss" && (
              <Button size="sm" onClick={run}>
                {ACTION_LABEL[action]}
              </Button>
            )}
            <Button size="sm" variant="ghost" onClick={on.dismiss}>
              {ACTION_LABEL.dismiss}
            </Button>
          </>
        }
      />
    </div>
  );
}
