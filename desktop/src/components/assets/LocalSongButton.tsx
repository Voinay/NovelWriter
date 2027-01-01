/** 只把文件拷贝进本地项目，不发往云端。 */
import { useRef, useState } from "react";
import { Music } from "lucide-react";
import { useI18n } from "../../i18n";
import { importProjectMusic } from "../../services/musicService";
import { useStudioStore } from "../../store/useStudioStore";

interface Props {
  disabled?: boolean;
  slug: string;
  onSaved?: () => void;
}

export function LocalSongButton({ disabled, slug, onSaved }: Props) {
  const { t } = useI18n();
  const input = useRef<HTMLInputElement>(null);
  const [saving, setSaving] = useState(false);
  const toast = useStudioStore(s => s.pushToast);
  const save = async (file: File) => {
    if (!slug || saving || disabled) return;
    setSaving(true);
    try {
      if (!/\.(mp3|wav|flac|ogg|m4a|aac)$/i.test(file.name) || !file.size || file.size > 50 * 1024 * 1024) {
        throw new Error(t("请选择非空音频，最大 50 MB", "Choose a nonempty audio file up to 50 MB"));
      }
      const data = await new Promise<string>((resolve, reject) => {
        const reader = new FileReader();
        reader.onload = () => resolve(String(reader.result));
        reader.onerror = reader.onabort = () => reject(new Error(t("读取失败", "Read failed")));
        reader.readAsDataURL(file);
      });
      await importProjectMusic({slug, trackId: "mv_master", title: file.name.replace(/\.[^.]+$/, ""), fileName: file.name, audioBase64: data});
      onSaved?.();
      toast("success", t("已保存到主曲候选，请试听并确认交付版本。", "Saved locally. Review your delivery selection."));
    } catch (err) {
      toast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
    }
  };
  return <>
    <input type="file" hidden ref={input} accept=".wav,.mp3,.m4a,.aac,.ogg,.flac" onChange={event => {
      const file = event.target.files?.[0];
      event.target.value = "";
      if (file) void save(file);
    }}/>
    <button type="button" className="ui-btn" disabled={!slug || disabled || saving}
      title={t("仅本地保存，最多 50 MB，无需登录音乐服务", "Local only, up to 50 MB. No music account needed.")}
      onClick={() => input.current?.click()}>
      <Music size={14}/>{saving ? t("保存中…", "Saving…") : t("导入主曲版本", "Import song version")}
    </button>
  </>;
}
