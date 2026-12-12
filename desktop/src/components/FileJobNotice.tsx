/** 文件任务按后端编号独立显示。核对按钮只清除本地提示，绝不自动重做业务写入。 */
import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { useI18n } from "../i18n";
import { callIpc, isTauriEnv } from "../services/ipcService";

interface Job {
  id: string;
  kind: string;
  phase: string;
  sequence: number;
  bytes: number;
  items: number;
}

async function control(action: string, id?: string) {
  return (await callIpc<Job[]>("control_file_job", { action, id })).data;
}

export function FileJobNotice() {
  const { t } = useI18n();
  const [rows, setRows] = useState<Job[]>([]);
  const [error, setError] = useState(false);
  useEffect(() => {
    if (!isTauriEnv()) return;
    let alive = true;
    let stop: (() => void) | undefined;
    const last = new Map<string, number>();
    const accept = (job: Job) => {
      if (!alive || !job || typeof job.id !== "string" || !/^[a-f0-9]{32}$/.test(job.id)
        || !["general", "pack", "sync", "audio", "scan", "branch"].includes(job.kind)
        || !["queued", "paused", "running", "stopping", "committing", "checking", "review", "done", "finished"].includes(job.phase)
        || ![job.items, job.bytes, job.sequence].every((value) => Number.isSafeInteger(value) && value >= 0)
        || (last.get(job.id) ?? -1) >= job.sequence) return;
      last.set(job.id, job.sequence);
      if (last.size > 512) last.delete(last.keys().next().value!);
      setRows((before) => {
        if (job.phase === "done") return before.filter((row) => row.id !== job.id);
        if (before.some((row) => row.id === job.id)) return before.map((row) => row.id === job.id ? job : row);
        return [...before, job];
      });
    };
    void listen<Job>("file-job-state", ({ payload }) => accept(payload)).then(async (dispose) => {
      if (!alive) { dispose(); return; }
      stop = dispose;
      (await control("review")).forEach(accept);
    }).catch(() => { if (alive) setError(true); });
    return () => { alive = false; stop?.(); };
  }, []);

  const act = async (job: Job, action: string) => {
    try {
      const remaining = await control(action, job.id);
      if (action === "ack" && !remaining.some((row) => row.id === job.id)) {
        setRows((before) => before.filter((row) => row.id !== job.id));
      }
    } catch { setError(true); }
  };
  if (!rows.length && !error) return null;
  const names: Record<string, string> = {
    pack: t("项目归档", "Project archive"), general: t("通用导出", "General export"),
    scan: t("读取项目", "Read project"), branch: t("创建分支", "Create branch"),
    sync: t("直连交付", "Direct delivery"), audio: t("音频读取", "Audio read"),
  };
  const labels: Record<string, string> = {
    queued: t("排队中", "Queued"), paused: t("已暂停", "Paused"), running: t("处理中", "Working"),
    finished: t("正在收尾", "Finishing"), stopping: t("正在停止", "Stopping"), committing: t("提交中", "Committing"),
    checking: t("提交耗时较长，请勿重复操作", "Slow commit. Do not retry."),
    review: t("请核对项目、导出目录或同步回执，勿重复提交", "Check files or receipts before retrying."),
  };
  return (
    <aside aria-label={t("文件任务", "File jobs")} className="fixed top-16 right-4 z-[90] flex flex-col gap-2 max-h-[50vh] overflow-auto w-80 max-w-[90vw]">
      {error && <button className="ui-card p-3 text-xs" onClick={() => setError(false)}>
        {t("无法更新任务状态，请核对当前操作。点击关闭", "Check the job status. Click to dismiss.")}
      </button>}
      {rows.map((job) => (
        <div key={job.id} className="ui-card p-3 text-xs shadow-lg">
          <div className="flex items-center justify-between gap-2">
            <strong>{names[job.kind]} · {job.id.slice(-6)}</strong>
            <time>{new Date(parseInt(job.id.slice(0, 16), 16)).toLocaleString()}</time>
          </div>
          <div className="mt-1">{labels[job.phase]}
            {job.bytes > 0 && <> · {(job.bytes / 1048576).toFixed(1)} MiB</>}
            {job.items > 0 && <> · {job.items} {t("项", "items")}</>}
          </div>
          {job.phase === "review" && job.kind === "branch" && (
            <div className="mt-1 break-all">
              {t("请检查项目根下的隐藏暂存目录，关闭提示会保留文件", "Check the hidden staging folder under the projects directory. Dismissing keeps the files.")}
              <code className="block select-text">.nw-fork-{job.id}</code>
            </div>
          )}
          <div className="flex gap-2">
            {["queued", "paused"].includes(job.phase) && (
              <button className="ui-btn mt-2" onClick={() => void act(job, job.phase === "queued" ? "pause" : "resume")}>
                {job.phase === "queued" ? t("暂停", "Pause") : t("继续", "Resume")}
              </button>
            )}
            {["queued", "paused", "running"].includes(job.phase) && (
              <button className="ui-btn mt-2" onClick={() => void act(job, "cancel")}>{t("取消", "Cancel")}</button>
            )}
            {job.phase === "review" && (
              <button className="ui-btn mt-2" onClick={() => void act(job, "ack")}>{t("已核对，关闭提示", "Checked. Dismiss")}</button>
            )}
          </div>
        </div>
      ))}
    </aside>
  );
}
