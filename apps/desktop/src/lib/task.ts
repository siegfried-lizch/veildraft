// 只允许当前任务更新界面。只记最后一次取消的 ID 会漏掉更早取消、随后才返回的请求。
export class TaskSlot {
  private active: string | null = null;

  begin(taskId: string) {
    this.active = taskId;
  }

  cancel(taskId: string) {
    if (this.active === taskId) this.active = null;
  }

  cancelled(taskId: string) {
    return this.active !== taskId;
  }
}
