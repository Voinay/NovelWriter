/**
 * CampaignBriefForm.tsx —— 版本化结构化活动 Brief 编辑器（无损往返保留多条卖点、CTA、强度、持续要求与班底授权）。
 */

import React, { useState } from "react";
import { FilePlus2, Plus, Save, Trash2 } from "lucide-react";

import { DurationField } from "../script/DurationField";
import { uploadCampaignAsset } from "../../services/campaignService";
import { readFileAsDataUrl } from "../../services/ipVaultService";
import { useStudioStore } from "../../store/useStudioStore";

import type { CampaignBrief, CastRightEntry, ClaimItem } from "../../types";

interface Props {
  slug: string;
  initialBrief: CampaignBrief;
  currentRev?: number | null;
  busy: boolean;
  onSave: (brief: CampaignBrief) => Promise<void>;
}

const splitLines = (v: string) => v.split(/\r?\n/).map((s) => s.trim()).filter(Boolean);

export const CampaignBriefForm: React.FC<Props> = ({ slug, initialBrief, currentRev, busy, onSave }) => {
  const pushToast = useStudioStore((s) => s.pushToast);
  const [brief, setBrief] = useState<CampaignBrief>(initialBrief);
  const [factsText, setFactsText] = useState(initialBrief.lockedStoryFacts.join("\n"));
  const [lastingText, setLastingText] = useState(initialBrief.lastingRequirements.join("\n"));
  const [castList, setCastList] = useState<CastRightEntry[]>(initialBrief.castAndRights);
  const [hasCommercial, setHasCommercial] = useState(Boolean(initialBrief.commercial));
  const [clientName, setClientName] = useState(initialBrief.commercial?.clientName ?? "");
  const [productSku, setProductSku] = useState(initialBrief.commercial?.productSku ?? "");
  const [commercialIntensity, setCommercialIntensity] = useState(initialBrief.commercial?.commercialIntensity || "soft_story");
  const [ctaText, setCtaText] = useState(initialBrief.commercial?.ctaText ?? "");
  const [claims, setClaims] = useState<ClaimItem[]>(
    initialBrief.commercial?.mandatoryClaims?.length
      ? initialBrief.commercial.mandatoryClaims
      : [],
  );
  const [forbiddenText, setForbiddenText] = useState((initialBrief.commercial?.forbiddenClaims ?? []).join("\n"));
  const [competitorText, setCompetitorText] = useState((initialBrief.commercial?.excludedCompetitors ?? []).join("\n"));
  const [adDisclosure, setAdDisclosure] = useState(initialBrief.commercial?.requireAdDisclosure ?? true);
  const [aiLabel, setAiLabel] = useState(initialBrief.commercial?.requireAiLabel ?? true);

  const handleUploadAsset = async (file: File) => {
    try {
      const dataUrl = await readFileAsDataUrl(file);
      const { data } = await uploadCampaignAsset({
        slug, kind: "brand_logo", label: file.name, fileName: file.name, base64Data: dataUrl,
      });
      setBrief((prev) => ({ ...prev, campaignAssets: [...prev.campaignAssets, data] }));
      pushToast("success", `已存入本项目隔离素材：${data.label}（不会进入全局 IP 库）`);
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    }
  };

  const addClaim = () => {
    const nextIdx = claims.length + 1;
    setClaims((prev) => [
      ...prev,
      { requirementId: `REQ-${String(nextIdx).padStart(2, "0")}`, text: "", verbatim: true, proofNote: "" },
    ]);
  };

  const updateClaim = (idx: number, patch: Partial<ClaimItem>) => {
    setClaims((prev) => prev.map((c, i) => (i === idx ? { ...c, ...patch } : c)));
  };

  const updateCast = (idx: number, patch: Partial<CastRightEntry>) => {
    setCastList((prev) => prev.map((c, i) => (i === idx ? { ...c, ...patch } : c)));
  };

  const handleSubmit = async (ev: React.FormEvent) => {
    ev.preventDefault();
    const cleanedClaims = claims
      .map((c, i) => ({
        requirementId: c.requirementId.trim() || `REQ-${String(i + 1).padStart(2, "0")}`,
        text: c.text.trim(),
        verbatim: c.verbatim,
        proofNote: c.proofNote.trim(),
      }))
      .filter((c) => c.text.length > 0);
    const next: CampaignBrief = {
      ...brief,
      lockedStoryFacts: splitLines(factsText),
      lastingRequirements: splitLines(lastingText),
      castAndRights: castList,
      commercial: hasCommercial
        ? {
            campaignName: initialBrief.commercial?.campaignName || brief.identity.title || slug,
            clientName: clientName.trim(),
            productSku: productSku.trim(),
            mandatoryClaims: cleanedClaims,
            forbiddenClaims: splitLines(forbiddenText),
            excludedCompetitors: splitLines(competitorText),
            commercialIntensity: commercialIntensity || "soft_story",
            ctaText: ctaText.trim(),
            requireAdDisclosure: adDisclosure,
            requireAiLabel: aiLabel,
          }
        : null,
    };
    await onSave(next);
  };

  return (
    <form onSubmit={(e) => void handleSubmit(e)} className="ui-card p-4 space-y-3 text-xs">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <span className="font-bold text-sm">① 活动 / 短片结构化 Brief {currentRev ? `（当前 rev ${currentRev}）` : "（新建 rev 1）"}</span>
        <button type="submit" disabled={busy} className="ui-btn ui-btn--primary text-xs">
          <Save className="w-3.5 h-3.5" />
          <span>保存为新版本 Brief</span>
        </button>
      </div>

      <div className="grid grid-cols-1 sm:grid-cols-3 gap-2.5">
        <label className="space-y-1">
          <span className="font-semibold">作品 / 活动标题</span>
          <input value={brief.identity.title} onChange={(e) => setBrief({ ...brief, identity: { ...brief.identity, title: e.target.value } })} className="ui-input text-xs w-full" placeholder="如：青纸鹤的风车节" />
        </label>
        <label className="space-y-1">
          <span className="font-semibold">交付形态</span>
          <select value={brief.durationBudget.deliveryKind} onChange={(e) => setBrief({ ...brief, durationBudget: { ...brief.durationBudget, deliveryKind: e.target.value } })} className="ui-select text-xs w-full">
            <option value="short_story_and_copy">短故事 + 宣发文案（可转分镜）</option>
            <option value="copy_only">纯宣发文案（零章交付，不生假章节）</option>
          </select>
        </label>
        {brief.durationBudget.deliveryKind !== "copy_only" && <div className="space-y-2">
          <DurationField single disabled={busy}
            value={{seconds: brief.durationBudget.deliveryTargetSec, mode: brief.durationBudget.durationMode ?? "reference"}}
            change={goal => setBrief({...brief, durationBudget: {...brief.durationBudget,
              deliveryTargetSec: goal?.seconds ?? 0, durationMode: goal?.mode ?? "ceiling"}})} />
          <label className="space-y-1">
            <span className="font-semibold">单独限制故事部分（秒，可选）</span>
            <input type="number" min={1} step={1} placeholder="留空沿用成片要求" value={brief.durationBudget.storyBudgetSec || ""}
              onChange={e => setBrief({...brief, durationBudget: {...brief.durationBudget, durationMode: brief.durationBudget.durationMode ?? "reference", storyBudgetSec: Number(e.target.value)}})} className="ui-input text-xs w-full" />
          </label>
        </div>}
      </div>

      <label className="block space-y-1">
        <span className="font-semibold">核心需求与画面目标</span>
        <textarea rows={2} value={brief.summaryPrompt} onChange={(e) => setBrief({ ...brief, summaryPrompt: e.target.value })} className="ui-textarea text-xs w-full" placeholder="例如：12月31日，青纸鹤敲起小鼓，新搭档主动转动风车，两位非人角色。" />
      </label>

      <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
        <label className="block space-y-1">
          <span className="font-semibold">不可改故事事实（每行一条）</span>
          <textarea rows={2} value={factsText} onChange={(e) => setFactsText(e.target.value)} className="ui-textarea text-xs w-full" placeholder={"12月31日\n青纸鹤往年独自转动风车"} />
        </label>
        <label className="block space-y-1">
          <span className="font-semibold">持续创作要求（每行一条，同步传给分镜）</span>
          <textarea rows={2} value={lastingText} onChange={(e) => setLastingText(e.target.value)} className="ui-textarea text-xs w-full" placeholder={"无对白但保留摇铃等自然器物声\n暖冬夜光质感"} />
        </label>
      </div>

      <div className="flex flex-wrap items-center gap-3 pt-1">
        <span className="font-semibold">声音约束：</span>
        <label className="inline-flex items-center gap-1"><input type="checkbox" checked={brief.sound.noDialogue} onChange={(e) => setBrief({ ...brief, sound: { ...brief.sound, noDialogue: e.target.checked } })} />无对白（仍允自然声）</label>
        <label className="inline-flex items-center gap-1"><input type="checkbox" checked={brief.sound.noCharacterVoice} onChange={(e) => setBrief({ ...brief, sound: { ...brief.sound, noCharacterVoice: e.target.checked } })} />无角色发声</label>
        <label className="inline-flex items-center gap-1"><input type="checkbox" checked={brief.sound.noNarration} onChange={(e) => setBrief({ ...brief, sound: { ...brief.sound, noNarration: e.target.checked } })} />无旁白</label>
        <label className="inline-flex items-center gap-1"><input type="checkbox" checked={brief.sound.noSfx} onChange={(e) => setBrief({ ...brief, sound: { ...brief.sound, noSfx: e.target.checked } })} />无音效</label>
        <label className="inline-flex items-center gap-1"><input type="checkbox" checked={brief.sound.requireSpokenPitch} onChange={(e) => setBrief({ ...brief, sound: { ...brief.sound, requireSpokenPitch: e.target.checked } })} />必须口播</label>
      </div>

      {castList.length > 0 && (
        <div className="pt-2 border-t border-[var(--studio-border)] space-y-1.5">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <span className="font-semibold">班底与授权范围（授权默认待确认，绝不因选角或命名自动放行）</span>
            {castList.some((c) => !c.channelAuthorized || (!c.portraitAuthorized && c.castMode !== "new_character")) && (
              <span className="text-[11px] text-[var(--studio-warn)]">存在待确认授权：可正常内部审阅，对外交付与发布前须核实勾选</span>
            )}
          </div>
          {castList.map((c, idx) => (
            <div key={`${c.memberId ?? c.roleName}-${idx}`} className="flex flex-wrap items-center gap-2 p-2 rounded bg-[var(--studio-elevated)]">
              <span className="font-semibold min-w-[72px]">{c.roleName || "未命名"}</span>
              <label className="inline-flex items-center gap-1"><input type="checkbox" checked={c.nonHuman} onChange={(e) => updateCast(idx, { nonHuman: e.target.checked })} />非人角色</label>
              <label className="inline-flex items-center gap-1"><input type="checkbox" checked={c.channelAuthorized} onChange={(e) => updateCast(idx, { channelAuthorized: e.target.checked })} />渠道授权</label>
              <label className="inline-flex items-center gap-1"><input type="checkbox" checked={c.portraitAuthorized} onChange={(e) => updateCast(idx, { portraitAuthorized: e.target.checked })} />肖像授权</label>
              <label className="inline-flex items-center gap-1"><input type="checkbox" checked={c.voiceAuthorized} onChange={(e) => updateCast(idx, { voiceAuthorized: e.target.checked })} />声纹授权</label>
              <input value={c.validUntil ?? ""} onChange={(e) => updateCast(idx, { validUntil: e.target.value.trim() || null })} className="ui-input text-[11px] w-32" placeholder="有效期 YYYY-MM-DD" />
            </div>
          ))}
        </div>
      )}

      <div className="pt-2 border-t border-[var(--studio-border)] space-y-2.5">
        <label className="inline-flex items-center gap-2 font-semibold cursor-pointer">
          <input type="checkbox" checked={hasCommercial} onChange={(e) => setHasCommercial(e.target.checked)} />
          <span>包含商业合作 / 品牌选品条款（无客户时留空，避免节日片变广告）</span>
        </label>
        {hasCommercial && (
          <div className="space-y-2.5 p-3 rounded-lg bg-[var(--studio-elevated)]">
            <div className="grid grid-cols-1 sm:grid-cols-4 gap-2">
              <input value={clientName} onChange={(e) => setClientName(e.target.value)} className="ui-input text-xs" placeholder="合作方 / 品牌名" />
              <input value={productSku} onChange={(e) => setProductSku(e.target.value)} className="ui-input text-xs" placeholder="产品 / SKU 名称" />
              <select value={commercialIntensity} onChange={(e) => setCommercialIntensity(e.target.value)} className="ui-select text-xs">
                <option value="soft_story">轻植入故事（soft_story）</option>
                <option value="balanced">剧情与卖点平衡（balanced）</option>
                <option value="direct_promo">直接种草宣发（direct_promo）</option>
              </select>
              <input value={ctaText} onChange={(e) => setCtaText(e.target.value)} className="ui-input text-xs" placeholder="收尾 CTA 文案（可选）" />
            </div>

            <div className="space-y-1.5">
              <div className="flex items-center justify-between">
                <span className="font-semibold">商业必露卖点清单（{claims.length} 条）</span>
                <button type="button" onClick={addClaim} className="ui-btn py-0.5 px-2 text-[11px]"><Plus className="w-3 h-3" /><span>新增卖点</span></button>
              </div>
              {claims.map((c, idx) => (
                <div key={idx} className="grid grid-cols-1 sm:grid-cols-12 gap-1.5 items-center">
                  <input value={c.requirementId} onChange={(e) => updateClaim(idx, { requirementId: e.target.value })} className="ui-input text-xs sm:col-span-2" placeholder="REQ-01" />
                  <input value={c.text} onChange={(e) => updateClaim(idx, { text: e.target.value })} className="ui-input text-xs sm:col-span-4" placeholder="必露卖点正文" />
                  <input value={c.proofNote} onChange={(e) => updateClaim(idx, { proofNote: e.target.value })} className="ui-input text-xs sm:col-span-4" placeholder="事实依据 / 检测报告说明" />
                  <label className="inline-flex items-center gap-1 sm:col-span-1"><input type="checkbox" checked={c.verbatim} onChange={(e) => updateClaim(idx, { verbatim: e.target.checked })} />逐字</label>
                  <button type="button" onClick={() => setClaims((prev) => prev.filter((_, i) => i !== idx))} className="ui-btn ui-btn--ghost p-1 sm:col-span-1" aria-label="删除卖点"><Trash2 className="w-3.5 h-3.5" /></button>
                </div>
              ))}
            </div>

            <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
              <textarea rows={2} value={forbiddenText} onChange={(e) => setForbiddenText(e.target.value)} className="ui-textarea text-xs" placeholder="禁止宣称 / 极限词（每行一条）" />
              <textarea rows={2} value={competitorText} onChange={(e) => setCompetitorText(e.target.value)} className="ui-textarea text-xs" placeholder="竞品排他禁用词（每行一条）" />
            </div>

            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="flex flex-wrap gap-3">
                <label className="inline-flex items-center gap-1"><input type="checkbox" checked={adDisclosure} onChange={(e) => setAdDisclosure(e.target.checked)} />广告可识别性标识</label>
                <label className="inline-flex items-center gap-1"><input type="checkbox" checked={aiLabel} onChange={(e) => setAiLabel(e.target.checked)} />AI 生成合成内容标识</label>
              </div>
              <label className="ui-btn text-xs cursor-pointer">
                <FilePlus2 className="w-3.5 h-3.5" />
                <span>上传项目限定 Logo / 素材（{brief.campaignAssets.length}）</span>
                <input hidden type="file" accept="image/*,.pdf,.txt" onChange={(e) => { const f = e.target.files?.[0]; e.target.value = ""; if (f) void handleUploadAsset(f); }} />
              </label>
            </div>
          </div>
        )}
      </div>
    </form>
  );
};
