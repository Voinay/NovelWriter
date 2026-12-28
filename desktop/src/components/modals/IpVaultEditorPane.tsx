/**
 * IpVaultEditorPane.tsx —— 单个常驻 IP 档案编辑区（人设圣经、家庭/伴生伙伴、真实商品图上传与周边企划）。
 */

import React, { useState } from "react";
import { Mic, Plus, Save, Sparkles, Trash2, Upload } from "lucide-react";

import { useI18n } from "../../i18n";
import { readFileAsDataUrl } from "../../services/ipVaultService";

import { IpVaultWorldAssetsSection } from "./IpVaultWorldAssetsSection";

import type { IpHeroProduct, IpMediaKind, IpMember, IpProfile } from "../../types";

interface Props {
  memberId?: string;
  draft: IpProfile;
  thumbs: Record<string, string>;
  saving: boolean;
  generatingMerch: boolean;
  isPersisted: boolean;
  onChange: (next: IpProfile) => void;
  onSave: () => void;
  onDelete: () => void;
  onUploadMedia: (kind: IpMediaKind, targetId: string, fileName: string, dataUrl: string) => void;
  onGenerateMerch: (ideaHint: string) => void;
}

export const IpVaultEditorPane: React.FC<Props> = ({
  draft, memberId,
  thumbs,
  saving,
  generatingMerch,
  isPersisted,
  onChange,
  onSave,
  onDelete,
  onUploadMedia,
  onGenerateMerch,
}) => {
  const { t } = useI18n();
  const [merchHint, setMerchHint] = useState("");

  const patchMember = (idx: number, patch: Partial<IpMember>) => {
    const next = draft.members.map((m, i) => (i === idx ? { ...m, ...patch } : m));
    onChange({ ...draft, members: next });
  };

  const patchProduct = (idx: number, patch: Partial<IpHeroProduct>) => {
    const next = draft.heroProducts.map((p, i) => (i === idx ? { ...p, ...patch } : p));
    onChange({ ...draft, heroProducts: next });
  };

  const handleFilePick = async (kind: IpMediaKind, id: string, e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    e.target.value = "";
    if (!file) return;
    const dataUrl = await readFileAsDataUrl(file);
    onUploadMedia(kind, id, file.name, dataUrl);
  };

  return (
    <div className="flex-1 min-h-0 overflow-y-auto p-5 space-y-5">
      <div className="flex items-center justify-between gap-3">
        <div className="text-sm font-semibold">
          {memberId ? draft.members.find(m => m.id === memberId)?.name : draft.name || t("新建常驻 IP 档案", "New Resident IP Profile")}
        </div>
        <div className="flex items-center gap-2">
          {!memberId && isPersisted && (
            <button type="button" onClick={onDelete} disabled={saving} className="ui-btn px-2.5 py-1.5 text-xs text-rose-500">
              <Trash2 className="w-3.5 h-3.5" />
              <span>{t("删除 IP", "Delete")}</span>
            </button>
          )}
          <button type="button" onClick={onSave} disabled={saving} className="ui-btn ui-btn--primary px-3 py-1.5 text-xs">
            <Save className="w-3.5 h-3.5" />
            <span>{saving ? t("保存中...", "Saving...") : memberId ? "保存演员档案" : t("保存 IP 档案", "Save IP")}</span>
          </button>
        </div>
      </div>

      {!memberId && <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
        <div>
          <label className="block text-[11px] font-semibold mb-1">{t("IP 中文名", "IP Name")}</label>
          <input value={draft.name} onChange={(e) => onChange({ ...draft, name: e.target.value })} className="ui-input text-xs" placeholder={t("例如：皮可一家", "e.g. Pico Family")} />
        </div>
        <div>
          <label className="block text-[11px] font-semibold mb-1">{t("英文名 / 出海名", "English Name")}</label>
          <input value={draft.englishName} onChange={(e) => onChange({ ...draft, englishName: e.target.value })} className="ui-input text-xs" placeholder="e.g. Pico Panda Family" />
        </div>
        <div className="sm:col-span-2">
          <label className="block text-[11px] font-semibold mb-1">{t("主视觉画风锁（实拍 / 3D 毛毡等，所有短片共享）", "Primary Locked Visual Style")}</label>
          <input value={draft.visualStyle} onChange={(e) => onChange({ ...draft, visualStyle: e.target.value })} className="ui-input text-xs" placeholder={t("例如：35mm 电影胶片高级感，或 3D 羊毛毡毛绒质感", "e.g. 35mm editorial cinema or 3D wool-felt plushie look")} />
        </div>
        <div className="sm:col-span-2">
          <label className="block text-[11px] font-semibold mb-1">{t("可选第二画风（如：二次元 3D 番剧切换版，支持整片或同集动态切入）", "Optional Alt Style (e.g. Stylized 3D Anime Mode)")}</label>
          <input value={draft.altVisualStyle ?? ""} onChange={(e) => onChange({ ...draft, altVisualStyle: e.target.value })} className="ui-input text-xs" placeholder={t("例如：次时代二次元 3D 番剧/游戏 CG 质感，高对比冷暖电影光影与粒子特效", "e.g. Stylized 3D anime/donghua CG cinema look")} />
        </div>
        <div className="sm:col-span-2">
          <label className="block text-[11px] font-semibold mb-1">{t("固定次元切换节点规则（同集动态切换实拍 ↔ 二次元 3D 时生效）", "Mid-Episode Style-Switch Trigger Rule")}</label>
          <input value={draft.styleSwitchTrigger ?? ""} onChange={(e) => onChange({ ...draft, styleSwitchTrigger: e.target.value })} className="ui-input text-xs" placeholder={t("例如：合体/感官共鸣变身瞬间整体切入二次元 3D，变身解除后通过光斑/眨眼转场切回实拍 35mm", "e.g. Switch to 3D anime on transformation, revert to live-action when released")} />
        </div>
        <div className="sm:col-span-2">
          <label className="block text-[11px] font-semibold mb-1">{t("世界观与日常活动舞台", "World & Activity Stage")}</label>
          <textarea rows={2} value={draft.worldHook} onChange={(e) => onChange({ ...draft, worldHook: e.target.value })} className="ui-textarea text-xs" />
        </div>
        <div>
          <label className="block text-[11px] font-semibold mb-1">{t("核心性格反差", "Personality Contrast")}</label>
          <input value={draft.personalityContrast} onChange={(e) => onChange({ ...draft, personalityContrast: e.target.value })} className="ui-input text-xs" />
        </div>
        <div>
          <label className="block text-[11px] font-semibold mb-1">{t("人设红线 / 2026 合规边界", "Red Lines & Compliance")}</label>
          <input value={draft.redLines} onChange={(e) => onChange({ ...draft, redLines: e.target.value })} className="ui-input text-xs" placeholder={t("禁穿越/重生/逆袭/霸总/硬广叫卖", "No clichés or hard-sell")} />
        </div>
      </div>}

      <div className="space-y-2.5 pt-2 border-t border-[var(--studio-border)]">
        {!memberId && <div className="flex items-center justify-between">
          <span className="text-xs font-semibold">{t(`参演成员 / 家庭与伴生体（${draft.members.length}）`, `Members & Beings (${draft.members.length})`)}</span>
          <button
            type="button"
            onClick={() => onChange({
              ...draft,
              members: [...draft.members, {
                id: `mem-${crypto.randomUUID()}`,
                name: "", englishName: "", role: "搭档", appearance: "", personality: "",
                catchphrase: "", abilityOrTrait: "", voicePrompt: "", isNonHuman: false,
              }],
            })}
            className="ui-btn px-2 py-1 text-[11px]"
          >
            <Plus className="w-3 h-3" /><span>{t("新增成员", "Add Member")}</span>
          </button>
        </div>}

        <div className="space-y-2.5">
          {draft.members.map((m, idx) => memberId && m.id !== memberId ? null : (
            <div key={m.id || idx} className="ui-card p-3 space-y-2">
              <div className="flex items-start gap-3">
                <div className="flex items-center gap-1.5 shrink-0">
                  <div className="w-14 h-14 rounded-lg overflow-hidden border border-[var(--studio-border)] bg-[var(--studio-muted-bg)] flex items-center justify-center" title={t("主画风参考图", "Primary Ref")}>
                    {m.refImageRel && thumbs[m.refImageRel] ? (
                      <img src={thumbs[m.refImageRel]} alt={m.name} className="w-full h-full object-cover" />
                    ) : (
                      <span className="text-[9px] text-[var(--studio-muted)]">{t("主图", "Main")}</span>
                    )}
                  </div>
                  {(draft.altVisualStyle || m.altRefImageRel) && (
                    <div className="w-14 h-14 rounded-lg overflow-hidden border border-violet-400/50 bg-[var(--studio-muted-bg)] flex items-center justify-center" title={t("二次元 3D / 第二画风参考图", "Alt Style Ref")}>
                      {m.altRefImageRel && thumbs[m.altRefImageRel] ? (
                        <img src={thumbs[m.altRefImageRel]} alt={`${m.name} 3D`} className="w-full h-full object-cover" />
                      ) : (
                        <span className="text-[9px] text-violet-500">{t("3D图", "Alt")}</span>
                      )}
                    </div>
                  )}
                </div>
                <div className="flex-1 grid grid-cols-2 sm:grid-cols-3 gap-2">
                  <input value={m.name} onChange={(e) => patchMember(idx, { name: e.target.value })} readOnly={!!memberId || !!m.sourceSlug} aria-label="来源名称" placeholder={t("来源名称", "Original name")} className="ui-input text-xs" />
                  <input aria-label="署名艺名" value={m.stageName ?? ""} onChange={(e) => patchMember(idx, { stageName: e.target.value })} placeholder={t("艺名（留空沿用来源名称）", "Stage name (optional)")} className="ui-input text-xs" />
                  <input aria-label="可迁移表演习惯" value={m.performance ?? ""} onChange={(e) => patchMember(idx, { performance: e.target.value })} placeholder={t("跨剧表演习惯，不写旧剧情", "Performance habits")} className="ui-input text-xs" />
                  <input value={m.role} onChange={(e) => patchMember(idx, { role: e.target.value })} placeholder={t("身份/角色", "Role")} className="ui-input text-xs" />
                  <label className="flex items-center gap-1.5 text-[11px] cursor-pointer">
                    <input type="checkbox" checked={m.isNonHuman} onChange={(e) => patchMember(idx, { isNonHuman: e.target.checked })} />
                    <span>{t("非人/小生物", "Non-human")}</span>
                  </label>
                </div>
                <div className="flex items-center gap-1">
                  {isPersisted && (
                    <>
                      <label className="ui-btn px-2 py-1 text-[11px] cursor-pointer" title={t("上传主画风参考图", "Upload primary ref image")}>
                        <Upload className="w-3 h-3" />
                        <span>{t("主图", "Main")}</span>
                        <input type="file" accept="image/png,image/jpeg,image/webp" className="hidden" onChange={(e) => void handleFilePick("member", m.id, e)} />
                      </label>
                      <label className="ui-btn px-2 py-1 text-[11px] cursor-pointer text-violet-500" title={t("上传二次元 3D / 第二画风参考图", "Upload alt style ref image")}>
                        <Upload className="w-3 h-3" />
                        <span>{t("3D图", "3D")}</span>
                        <input type="file" accept="image/png,image/jpeg,image/webp" className="hidden" onChange={(e) => void handleFilePick("member_alt", m.id, e)} />
                      </label>
                      <label
                        className={`ui-btn px-2 py-1 text-[11px] cursor-pointer ${m.voiceAudioRel ? "text-emerald-600 dark:text-emerald-400 border-emerald-500/40" : ""}`}
                        title={m.voiceAudioRel ? t("已锁定参考声纹，点此替换（WAV/MP3/M4A）", "Locked voice clip, click to replace") : t("上传锁定参考声纹（WAV/MP3/M4A），跨集零抽卡", "Upload locked voice clip (WAV/MP3/M4A)")}
                      >
                        <Mic className="w-3 h-3" />
                        <span>{m.voiceAudioRel ? t("已锁声", "Voice ✓") : t("锁声纹", "Voice")}</span>
                        <input type="file" accept="audio/wav,audio/mpeg,audio/mp4,.wav,.mp3,.m4a" className="hidden" onChange={(e) => void handleFilePick("member_voice", m.id, e)} />
                      </label>
                    </>
                  )}
                  {!memberId && <button type="button" onClick={() => onChange({ ...draft, members: draft.members.filter((_, i) => i !== idx) })} className="ui-btn px-1.5 py-1 text-rose-500">
                    <Trash2 className="w-3 h-3" />
                  </button>}
                </div>
              </div>
              <input value={m.appearance} onChange={(e) => patchMember(idx, { appearance: e.target.value })} placeholder={t("外观视觉锤（用于锁定定妆与防跑偏）", "Visual anchors")} className="ui-input text-xs" />
              <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
                <input value={m.personality} onChange={(e) => patchMember(idx, { personality: e.target.value })} placeholder={t("性格与口癖", "Personality & catchphrase")} className="ui-input text-xs" />
                <input value={m.abilityOrTrait} onChange={(e) => patchMember(idx, { abilityOrTrait: e.target.value })} placeholder={t("特殊能力 / 附身技能 / 标志习惯", "Special ability or quirk")} className="ui-input text-xs" />
              </div>
              <input value={m.voicePrompt} onChange={(e) => patchMember(idx, { voicePrompt: e.target.value })} placeholder={t("专业 7 维声学 Voice Design 描述（声龄+音区+共鸣+气声+语调+语境）", "7D Acoustic Voice Design prompt")} className="ui-input text-xs" />
            </div>
          ))}
        </div>
      </div>

      {!memberId && <><IpVaultWorldAssetsSection
        draft={draft}
        thumbs={thumbs}
        isPersisted={isPersisted}
        onChange={onChange}
        onUploadMedia={onUploadMedia}
      />

      <div className="space-y-2.5 pt-2 border-t border-[var(--studio-border)]">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <span className="text-xs font-semibold">{t(`主角实物商品 / 孵化周边（${draft.heroProducts.length} · 永久防去重保护）`, `Hero Products & Merch (${draft.heroProducts.length})`)}</span>
          <button
            type="button"
            onClick={() => onChange({
              ...draft,
              heroProducts: [...draft.heroProducts, {
                id: `prod-${String(draft.heroProducts.length + 1).padStart(2, "0")}`,
                name: "", kind: "uploaded_product", description: "", emotionalHook: "", visualPrompt: "", sourceNote: "",
              }],
            })}
            className="ui-btn px-2 py-1 text-[11px]"
          >
            <Plus className="w-3 h-3" /><span>{t("添加实物/周边", "Add Product")}</span>
          </button>
        </div>

        {isPersisted && (
          <div className="flex items-center gap-2">
            <input value={merchHint} onChange={(e) => setMerchHint(e.target.value)} placeholder={t("可选：输入想孵化的周边方向（如：蓝书包挂件、发光水母夜灯）", "Optional merch idea...")} className="ui-input text-xs flex-1" />
            <button type="button" disabled={generatingMerch} onClick={() => { onGenerateMerch(merchHint); setMerchHint(""); }} className="ui-btn ui-btn--primary px-2.5 py-1.5 text-xs shrink-0">
              <Sparkles className="w-3.5 h-3.5" />
              <span>{generatingMerch ? t("企划中...", "Generating...") : t("AI 周边企划卡", "AI Merch Card")}</span>
            </button>
          </div>
        )}

        <div className="space-y-2.5">
          {draft.heroProducts.map((p, idx) => (
            <div key={p.id || idx} className="ui-card p-3 space-y-2">
              <div className="flex items-start gap-3">
                <div className="w-16 h-16 rounded-lg overflow-hidden shrink-0 border border-[var(--studio-border)] bg-[var(--studio-muted-bg)] flex items-center justify-center">
                  {p.refImageRel && thumbs[p.refImageRel] ? (
                    <img src={thumbs[p.refImageRel]} alt={p.name} className="w-full h-full object-cover" />
                  ) : (
                    <span className="text-[10px] text-[var(--studio-muted)]">{t("待传实图", "No Img")}</span>
                  )}
                </div>
                <div className="flex-1 grid grid-cols-2 gap-2">
                  <input value={p.name} onChange={(e) => patchProduct(idx, { name: e.target.value })} placeholder={t("商品/周边名称", "Product name")} className="ui-input text-xs" />
                  <select value={p.kind} onChange={(e) => patchProduct(idx, { kind: e.target.value })} className="ui-input text-xs">
                    <option value="uploaded_product">{t("用户上传真实商品/选品", "Uploaded Real Product")}</option>
                    <option value="merch_concept">{t("IP 自有周边企划", "IP Merch Concept")}</option>
                  </select>
                </div>
                <div className="flex items-center gap-1">
                  {isPersisted && (
                    <label className="ui-btn px-2 py-1 text-[11px] cursor-pointer" title={t("上传真实商品/实物参考图", "Upload real product photo")}>
                      <Upload className="w-3 h-3" />
                      <span>{t("传实图", "Photo")}</span>
                      <input type="file" accept="image/png,image/jpeg,image/webp" className="hidden" onChange={(e) => void handleFilePick("product", p.id, e)} />
                    </label>
                  )}
                  <button type="button" onClick={() => onChange({ ...draft, heroProducts: draft.heroProducts.filter((_, i) => i !== idx) })} className="ui-btn px-1.5 py-1 text-rose-500">
                    <Trash2 className="w-3 h-3" />
                  </button>
                </div>
              </div>
              <input value={p.description} onChange={(e) => patchProduct(idx, { description: e.target.value })} placeholder={t("外观材质与结构锚点（防止 AI 视频变形）", "Visual & material description")} className="ui-input text-xs" />
              <input value={p.emotionalHook} onChange={(e) => patchProduct(idx, { emotionalHook: e.target.value })} placeholder={t("剧情情感切入点（非硬广，如何自然融入故事）", "Story emotional hook (no hard-sell)")} className="ui-input text-xs" />
            </div>
          ))}
        </div>
      </div></>}
    </div>
  );
};
