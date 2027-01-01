/** 单篇声音设计只读已保存的版本。生成或导入音频与文字规划分开，费用与素材状态分别显示。 */
import { useState } from "react";
import { Music2 } from "lucide-react";

import { useI18n } from "../../i18n";
import { arrangeStorySound, previewStorySound } from "../../services/musicService";
import { useStudioStore } from "../../store/useStudioStore";
import type { ProjectDetail } from "../../types";

interface Props {
  detail: ProjectDetail;
  hasChanges: boolean;
  disabled: boolean;
  lock: (active: boolean) => void;
}

/** 只有已有可用正文的短作品能请求；长篇和纯文案的音乐工作台保持原状。 */
export function StorySoundCard({ detail, hasChanges, disabled, lock }: Props) {
  const { t } = useI18n();
  const [error, setError] = useState("");
  const [working, setWorking] = useState(false);
  const [mixing, setMixing] = useState(false);
  const [preview, setPreview] = useState<Awaited<ReturnType<typeof previewStorySound>>["data"]>();
  const ws = detail.workspace;
  const slug = detail.overview.slug;
  if (!ws || !["ip_story", "commercial_campaign"].includes(ws.projectMode)
    || ws.deliveryKind === "copy_only" || detail.overview.chapterCount !== 1) return null;
  const score = detail.musicPack?.story_score;
  const permitted = ws.allowedActions.includes("compile_drama") && !ws.approvalStale && !ws.metadataConflict;
  const listen = async () => {
    lock(true);
    setMixing(true);
    setError("");
    setPreview(undefined);
    try {
      const { data } = await previewStorySound(slug);
      if (useStudioStore.getState().activeDetail?.overview.slug === slug) setPreview(data);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setMixing(false);
      lock(false);
    }
  };
  const run = async () => {
    setPreview(undefined);
    lock(true);
    setWorking(true);
    setError("");
    try {
      const { data, timestamp } = await arrangeStorySound(slug);
      const store = useStudioStore.getState();
      if (store.activeDetail?.overview.slug === slug) store.applyUpdatedDetail(data, timestamp);
      store.pushToast("success", t("已保存声音方案，尚未生成音频。", "Sound plan saved. No audio was generated."));
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      lock(false);
      setWorking(false);
    }
  };
  const music = score?.music;
  return <section className="ui-card space-y-2 p-4 text-xs" aria-busy={working || mixing}>
    <div className="flex flex-wrap items-center justify-between gap-2">
      <h3 className="flex items-center gap-2 font-semibold"><Music2 size={15}/>{t("短稿声音设计", "Short work sound design")}</h3>
      <button type="button" className="ui-btn ui-btn--primary" onClick={() => void run()}
        disabled={disabled || working || mixing || hasChanges || !permitted}>
        {working ? t("正在设计…", "Designing…") : score ? t("按已保存稿重新设计", "Refresh from saved text") : t("按已保存稿设计声音", "Plan sound from saved text")}
      </button>
    </div>
    <p className="text-[var(--studio-text-muted)]">{t(
      "调用文字模型分析已保存的短稿和本机音效名录，可能计费。缺少配乐时最多向原模型补一次。只新增方案，已有曲目保留。音频生成和导入另行操作。",
      "A text model reads the saved piece and local sound names. Charges may apply, including one optional score correction. Previous tracks are kept. Generate or import audio separately.",
    )}</p>
    {!permitted && <p role="status">{ws.blockedReasons.compile_drama ?? t("请先确认当前稿件。", "Approve this version first.")}</p>}
    {hasChanges && <p role="status">{t("请先保存配乐修改。", "Save your music edits first.")}</p>}
    {error && <p role="alert">{error}</p>}
    {score && <>
      <p className="leading-relaxed">{score.idea}</p>
      <button type="button" className="ui-btn" onClick={() => void listen()}
        disabled={disabled || working || mixing || hasChanges || !permitted}>
        {mixing ? t("正在本机混音…", "Mixing locally…") : t("本地试听配乐与音效", "Preview score and effects locally")}
      </button>
      {preview && permitted && !hasChanges && <div className="space-y-1" role="group"
        aria-label={t("声音预演", "Sound preview")}>
        <audio className="w-full" controls preload="metadata" src={`data:audio/wav;base64,${preview.wavBase64}`} />
        <p>{preview.music ?? t("无配乐", "No music")} · {preview.sounds.join(" / ") || t("无音效", "No effects")}</p>
        {preview.notes.map(note => <p key={note} className="text-[var(--studio-text-muted)]">{note}</p>)}
      </div>}
      <p>{t("预估全长", "Estimated length")} {score.seconds}s · {music
        ? <>{music.title} · {music.start_sec}–{music.end_sec}s {music.quiet?.map(([a, b], i) =>
          <span className="ml-2" key={i}>{t("音乐留白", "Quiet")} {a}–{b}s</span>)}</>
        : t("不加配乐", "No score")}</p>
      {score.effects?.length > 0 && <ul className="space-y-1">{score.effects.map((fx, i) =>
        <li key={i} className="flex items-baseline gap-2">
          <span className="w-14 shrink-0 tabular-nums">{fx.at_sec}s</span>
          <b>{fx.name}</b>{fx.foreground && <span>{t("前景", "Foreground")}</span>}<span className="text-[var(--studio-text-muted)]">{fx.anchor}</span>
        </li>)}</ul>}
      {score.missing?.length > 0 && <p>{t("未配入", "Not matched")} · {score.missing.join(" / ")}</p>}
      <p className="text-[var(--studio-text-muted)]">{t(
        "时间仅用于预演。文字或时长改动后请重新设计。为该曲目选用音频并开启单集自动后期后，系统将按分镜核对拟音，配乐只播一次。",
        "Timings are estimates. Refresh after text or duration changes. Select a take and enable post-production to check effects against shots and play the score once.",
      )}</p>
    </>}
  </section>;
}
