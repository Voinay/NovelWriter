/** 自动后期仅接收主进程脱敏回执。显式点击才读取本机配对配置，切换页面不重复启动。 */
import { useCallback, useEffect, useRef, useState } from "react";
import { callIpc } from "../../services/ipcService";
import { useI18n } from "../../i18n";
import type { AiCanvasExportOptions, DramaEpisode, ExportBundleReceipt } from "../../types";

interface Props {
  options: AiCanvasExportOptions;
  set: (options: AiCanvasExportOptions) => void;
  episodes: DramaEpisode[];
}

export function PostOptions({ options, set, episodes }: Props) {
  const mode = options.postMode ?? "off";
  return (
    <section className="rounded-lg p-3 bg-[var(--studio-elevated)] space-y-2 text-xs">
      <div className="flex flex-wrap items-center gap-3">
        <label className="flex items-center gap-2">
          <strong className="shrink-0">自动后期</strong>
          <select className="ui-select text-xs" value={mode} onChange={(e) => set({
            ...options, postMode: e.target.value as AiCanvasExportOptions["postMode"],
            postEpisode: options.postEpisode ?? episodes[0]?.episode_num ?? 1,
          })}>
            <option value="off">关闭 · 常规导出</option>
            <option value="director" disabled={!episodes.length}>按导演稿配乐与拟音</option>
            <option value="score" disabled={!episodes.length}>另加后期配乐与拟音</option>
            <option value="effects" disabled={!episodes.length}>保留同期声，只补拟音</option>
          </select>
        </label>
        {mode !== "off" && <select aria-label="自动后期分集" className="ui-select text-xs max-w-xs"
          value={options.postEpisode ?? 1} onChange={(e) => set({ ...options, postEpisode: Number(e.target.value) })}>
          {episodes.map((ep) => <option key={ep.episode_num} value={ep.episode_num}>第 {ep.episode_num} 集 · {ep.title}</option>)}
        </select>}
      </div>
      {mode !== "off" && <p className="m-0 leading-relaxed text-[var(--studio-text-secondary)]">
        仅用于新工程。打包后连接本机 AI Canvas，收齐本集成片后自动剪辑和合成。保留原声与对白，按分镜时间补声音。不会调用生成模型。
        {mode === "score" && "此选项会覆盖导演稿中的无配乐建议。"}
      </p>}
    </section>
  );
}

interface Progress { running: boolean; finished: boolean; message: string }

type PostReceipt = Pick<ExportBundleReceipt, "slug" | "archiveSha256" | "nativeProjectPath"> & {
  post?: ExportBundleReceipt["post"] | null;
};

/** 复用同一受控 IPC。短片模式只回填时间线，不发起合成。 */
export function PostDelivery({ receipt, film = false }: { receipt: PostReceipt; film?: boolean }) {
  const { t } = useI18n();
  const [status, setStatus] = useState<Progress>();
  const [pending, setPending] = useState(false);
  const serial = useRef(0);
  const updated = useRef(0);
  const run = useCallback(async (action: "connect" | "status" | "stop") => {
    const id = ++serial.current;
    if (action !== "status") setPending(true);
    try {
      const result = await callIpc<Progress>("canvas_post_cmd", {
        slug: receipt.slug, digest: receipt.archiveSha256, action,
      });
      if (id === serial.current && result.timestamp >= updated.current) {
        updated.current = result.timestamp;
        setStatus(result.data);
      }
    } catch (e) {
      if (id === serial.current) setStatus({ running: false, finished: false,
        message: e instanceof Error ? e.message : "无法读取后期状态" });
    } finally {
      if (action !== "status") setPending(false);
    }
  }, [receipt.slug, receipt.archiveSha256]);
  useEffect(() => {
    if (pending || (status && !status.running)) return;
    const timer = setTimeout(() => void run("status"), status ? 1800 : 0);
    return () => clearTimeout(timer);
  }, [pending, run, status]);
  const plan = receipt.post;
  if (!plan) return null;
  return (
    <section className="ui-card p-3 space-y-2 text-xs">
      <strong>{t("已打包","Packaged")} · {t(`第 ${plan.episode} 集`,`Episode ${plan.episode}`)} · {plan.shots} {t("段","clips")} · {plan.seconds.toFixed(2)}s</strong>
      {film && <p>{t("连接后，素材到齐时将按分镜时长回填画面、字幕和已选声音。请在剪辑器审看后导出，不会自动合成。",
        "Once connected, the editor will assemble available clips, timed text and selected audio when all clips are ready. Review the timeline before exporting manually.")}</p>}
      <p className="m-0">{t("时间线配乐","Timeline music")} {plan.music ?? t("未添加","None")}</p>
      {plan.sounds.length > 0 && <details>
        <summary className="cursor-pointer">{t(`查看 ${plan.sounds.length} 个拟音计划点`,`Show ${plan.sounds.length} sound cues`)}</summary>
        <div className="py-2 leading-relaxed">{plan.sounds.join(" / ")}</div>
      </details>}
      {plan.notes.map((text) => <p key={text} className="m-0">{text}</p>)}
      {!status?.finished && !status?.running && <p className="text-[var(--studio-text-secondary)] leading-relaxed m-0">
        {t("AI-Canvas 设置 → MCP 控制 → 本机 stdio，开启并复制客户端配置。点击连接仅在本机内存使用一次。",
          "In AI-Canvas settings, enable local stdio under MCP control and copy the client configuration. Connect uses it once in local memory. ")}
        {receipt.nativeProjectPath ? t("打开本次生成的 project.aicproj","Open the new project.aicproj") : t("将本次包导入为新项目","Import this archive as a new project")}
        {t(`，进入第 ${plan.episode} 集。等待期间请保持两款应用运行，关闭独立剪辑窗口。`,
          ` and go to episode ${plan.episode}. Keep both apps running and close the separate editor window.`)}
      </p>}
      <div className="flex items-center gap-3 flex-wrap">
        {!status?.finished && <button type="button" className="ui-btn" disabled={pending}
          onClick={() => void run(status?.running ? "stop" : "connect")}>
          {status?.running ? t("停止监听","Stop listening") : t("读取剪贴板配置并连接","Connect using clipboard configuration")}
        </button>}
        <span role="status">{status?.message}</span>
      </div>
    </section>
  );
}
