/** 项目配乐交付。播放器只试听，显式选用才改变该轨交付版本。 */
import { useEffect, useRef, useState } from "react";
import { useI18n } from "../../i18n";
import { chooseMusicVersion, listMusicVersions, readProjectMusicAudio, type MusicVersion } from "../../services/musicService";
import { useStudioStore } from "../../store/useStudioStore";
import { LocalSongButton } from "./LocalSongButton";

interface Props { slug: string; revision: number; onSaved: () => void }

export function MusicVersions({slug, revision, onSaved}: Props) {
  const { t } = useI18n();
  const [versions, setVersions] = useState<MusicVersion[]>([]);
  const [preview, setPreview] = useState<{name: string; src: string}>();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const toast = useStudioStore(s => s.pushToast);
  const audio = useRef<HTMLAudioElement>(null);
  useEffect(() => {
    let live = true;
    void listMusicVersions(slug).then(({data}) => {
      if (live) { setVersions(data); setError(""); }
    }).catch(err => { if (live) setError(String(err)); });
    return () => { live = false; };
  }, [slug, revision]);

  async function run(action: () => Promise<void>) {
    setBusy(true);
    try { await action(); }
    catch (e) { toast("error", e instanceof Error ? e.message : String(e)); }
    finally { setBusy(false); }
  }
  const previewTrack = (v: MusicVersion) => run(async () => {
    audio.current?.pause();
    setPreview(undefined);
    const { data } = await readProjectMusicAudio(slug, v.fileName);
    setPreview({ name: v.fileName, src: data });
  });
  const change = (v: MusicVersion) => run(async () => {
    if (v.pinned && !window.confirm(t("解除锁定后将按原来的文件交付，确认继续？", "Unlock and revert to the default files?"))) return;
    await chooseMusicVersion(slug, v.fileName, !v.pinned);
    onSaved();
    toast("success", v.pinned ? t("已解除锁定", "Unlocked") : t("已锁定该轨交付版本", "Delivery version locked"));
  });
  return <section className="ui-card space-y-3 p-4 text-xs">
    <div className="flex flex-wrap items-center justify-between gap-2">
      <h3 className="font-semibold">{t("主曲与配乐版本", "Song & soundtrack versions")}</h3>
      <LocalSongButton slug={slug} onSaved={onSaved} disabled={busy}/>
    </div>
    <p className="text-[var(--studio-text-muted)]">
      {t("本地歌曲、外部回传和生成结果都能用。首版默认随素材包交付，新版先保留为候选。选用只影响同一轨。短稿声音方案需另开单集自动后期才会铺入时间线。",
        "Use local, returned or generated songs. First takes are included by default. New versions stay local until selected for the same track. Story sound plans require single-episode post-production for timeline placement.")}
    </p>
    {error && <p role="alert">{error}</p>}
    {preview && <audio className="w-full" controls autoPlay ref={audio} src={preview.src} key={preview.name}
      onError={() => toast("error", t("当前播放器无法解码此文件，请检查音频格式。", "Unable to play this format."))}/>}
    <div className="max-h-64 overflow-y-auto space-y-2">
      {[...versions].reverse().map(v => <div key={v.fileName} className="flex flex-wrap items-center gap-2">
        <div className="min-w-0 flex-1" title={v.fileName}>
          <div className="truncate font-medium">{preview?.name === v.fileName && "▶ "}{v.title}</div>
          <div className="truncate text-[var(--studio-text-muted)]">
            {v.trackId === "mv_master" ? t("主曲", "Main song") : v.trackId} · {v.engineLabel} · {v.fileName.split(".").pop()} · {(v.sizeBytes / 1048576).toFixed(2)} MB · {v.createdAt && new Date(v.createdAt).toLocaleString()}
          </div>
        </div>
        <span>{v.missing ? t("文件缺失", "Missing") : v.pinned ? t("已锁定", "Locked") : v.active ? t("默认交付", "Default") : t("候选", "Candidate")}</span>
        <button className="ui-btn" type="button" disabled={busy || v.missing}
          onClick={() => void previewTrack(v)}>{t("试听", "Preview")}</button>
        <button className="ui-btn" type="button" disabled={busy}
          onClick={() => void change(v)}>{v.pinned ? t("解锁", "Unlock") : t("选用并锁定", "Select & lock")}</button>
      </div>)}
    </div>
  </section>;
}
