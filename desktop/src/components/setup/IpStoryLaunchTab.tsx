/**
 * IpStoryLaunchTab.tsx —— 立项台「⭐ IP 独立故事 / 周边种草 / 创意广告」启动面板（按小说宇宙自选资产 + 4 档一键预设）。
 */

import React, { useEffect, useState } from "react";
import { Sparkles, Star } from "lucide-react";

import { buildZeroChapterCampaignBrief, IP_ASSET_PRESETS, IP_STORY_TYPES, type AssetPresetId } from "./campaignDraftSeed";
import { useI18n } from "../../i18n";
import { ipVaultService, storyProfiles } from "../../services/ipVaultService";
import { useStudioStore } from "../../store/useStudioStore";

import type { CampaignBrief, IpProfile, IpStoryType, LaunchIpStoryInput } from "../../types";

interface Props {
  slug: string;
  contentLanguage: string;
  selectedSkillIds: string[];
  busy: boolean;
  onLaunch: (input: LaunchIpStoryInput) => void;
  onCreateDraftBrief: (brief: CampaignBrief) => void;
}

export const IpStoryLaunchTab: React.FC<Props> = ({
  slug,
  contentLanguage,
  selectedSkillIds,
  busy,
  onLaunch,
  onCreateDraftBrief,
}) => {
  const { t } = useI18n();
  const setIpVaultModalOpen = useStudioStore((s) => s.setIpVaultModalOpen);
  const ipVaultModalOpen = useStudioStore((s) => s.ipVaultModalOpen);

  const [profiles, setProfiles] = useState<IpProfile[]>([]);
  const [ipId, setIpId] = useState("");
  const [storyType, setStoryType] = useState<IpStoryType>("unit_story");
  const [roles, setRoles] = useState<Record<string, string>>({});
  const [memberIds, setMemberIds] = useState<string[]>([]);
  const [sceneIds, setSceneIds] = useState<string[]>([]);
  const [propIds, setPropIds] = useState<string[]>([]);
  const [productIds, setProductIds] = useState<string[]>([]);
  const [targetChars, setTargetChars] = useState(800);
  const [targetSec, setTargetSec] = useState(60);
  const [storyBudgetSec, setStoryBudgetSec] = useState<string>("");
  const [noDialogue, setNoDialogue] = useState(false);
  const [noCharacterVoice, setNoCharacterVoice] = useState(false);
  const [noNarration, setNoNarration] = useState(false);
  const [noSfx, setNoSfx] = useState(false);
  const [styleMode, setStyleMode] = useState<"primary" | "alt" | "hybrid">("primary");
  const [switchTrigger, setSwitchTrigger] = useState("");
  const [idea, setIdea] = useState("");

  const applyPreset = (ip: IpProfile | undefined, preset: AssetPresetId) => {
    if (!ip) return;
    const allM = ip.members.map((m) => m.id);
    const allS = (ip.signatureScenes ?? []).map((s) => s.id);
    const allP = (ip.signatureProps ?? []).map((p) => p.id);
    const allProd = ip.heroProducts.map((p) => p.id);
    if (preset === "golden4") {
      setMemberIds(allM.slice(0, 2));
      setSceneIds(allS.slice(0, 1));
      setPropIds(allP.slice(0, 1));
      setProductIds(allProd.slice(0, 1));
    } else if (preset === "full_world") {
      setMemberIds(allM);
      setSceneIds(allS);
      setPropIds(allP);
      setProductIds(allProd);
    } else if (preset === "duo_only") {
      setMemberIds(allM.slice(0, 2));
      setSceneIds([]);
      setPropIds([]);
      setProductIds([]);
    } else {
      setMemberIds(allM.slice(0, 1));
      setSceneIds(allS.slice(0, 1));
      setPropIds([]);
      setProductIds(allProd.slice(0, 1));
    }
  };

  useEffect(() => {
    void ipVaultService.listProfiles().then(storyProfiles).then((list) => {
      setProfiles(list);
      if (list.length > 0 && !list.some((x) => x.id === ipId)) {
        const first = list[0];
        setIpId(first.id);
        setStyleMode(first.styleSwitchTrigger ? "hybrid" : "primary");
        setSwitchTrigger(first.styleSwitchTrigger ?? "");
        applyPreset(first, "golden4");
      }
    }).catch(() => undefined);
  }, [ipVaultModalOpen]); // eslint-disable-line react-hooks/exhaustive-deps

  const activeIp = profiles.find((x) => x.id === ipId) ?? null;

  const handleSwitchIp = (nextId: string) => {
    setIpId(nextId);
    const found = profiles.find((x) => x.id === nextId);
    setStyleMode(found?.styleSwitchTrigger ? "hybrid" : "primary");
    setSwitchTrigger(found?.styleSwitchTrigger ?? "");
    applyPreset(found, "golden4");
  };

  const toggle = (list: string[], id: string, setter: (v: string[]) => void) => {
    setter(list.includes(id) ? list.filter((x) => x !== id) : [...list, id]);
  };

  if (profiles.length === 0) {
    return (
      <div className="rounded-xl border border-dashed border-[var(--studio-border)] p-6 text-center space-y-3">
        <div className="text-sm font-semibold">{t("先在「IP 资产库」创建或导入一份 IP 档案", "Create or import a Novel IP in IP Vault")}</div>
        <p className="text-xs text-[var(--studio-muted)]">
          {t("按小说收录人物、招牌场景、标志道具武器与商品图后，可在此按需勾选资产无限开独立故事与商业短片。", "Organize cast, scenes, props & products per novel IP, then pick any combo to launch stories.")}
        </p>
        <button type="button" onClick={() => setIpVaultModalOpen(true, "edit")} className="ui-btn ui-btn--primary px-4 py-2 text-xs">
          <Star className="w-3.5 h-3.5" /><span>{t("打开 IP 资产库", "Open IP Vault")}</span>
        </button>
      </div>
    );
  }

  return (
    <div className="space-y-3.5">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex-1 min-w-[220px]">
          <label className="block text-xs font-semibold mb-1">{t("这里沿用一个 IP 的素材。跨 IP 选人请用「灵感开新书 → 邀请演员」", "Select Novel / Resident IP")}</label>
          <select value={ipId} onChange={(e) => handleSwitchIp(e.target.value)} className="ui-input text-xs">
            {profiles.map((p) => (
              <option key={p.id} value={p.id}>{p.name}{p.englishName ? ` (${p.englishName})` : ""}</option>
            ))}
          </select>
        </div>
        <button type="button" onClick={() => setIpVaultModalOpen(true, "edit")} className="ui-btn px-3 py-1.5 text-xs mt-5">
          <Star className="w-3.5 h-3.5 text-amber-500" />
          <span>{t("管理 IP 素材", "Manage IP & Voice Locks")}</span>
        </button>
      </div>

      <div className="grid grid-cols-1 sm:grid-cols-3 gap-2">
        {IP_STORY_TYPES.map((st) => (
          <button
            key={st.id}
            type="button"
            onClick={() => setStoryType(st.id)}
            className={`text-left p-2.5 rounded-lg border text-xs transition ${
              storyType === st.id
                ? "border-[var(--studio-accent)] bg-[var(--studio-accent)]/10"
                : "border-[var(--studio-border)] hover:bg-[var(--studio-muted-bg)]"
            }`}
          >
            <div className="font-semibold">{t(st.zh, st.en)}</div>
            <div className="text-[11px] text-[var(--studio-muted)] mt-0.5 leading-snug">{st.hint}</div>
          </button>
        ))}
      </div>

      {activeIp && activeIp.altVisualStyle && (
        <div className="space-y-2 rounded-lg border border-[var(--studio-border)] p-2.5">
          <div className="flex flex-wrap items-center gap-2 text-xs">
            <span className="text-[11px] font-semibold text-[var(--studio-muted)]">{t("本集画风世界：", "Visual Mode:")}</span>
            <button type="button" onClick={() => setStyleMode("primary")} className={`px-2.5 py-1 rounded-md border text-[11px] ${styleMode === "primary" ? "border-[var(--studio-accent)] bg-[var(--studio-accent)]/15 font-semibold" : "border-[var(--studio-border)] opacity-70"}`}>
              {t("🎬 全片实拍", "🎬 Full Primary")}
            </button>
            <button type="button" onClick={() => setStyleMode("hybrid")} className={`px-2.5 py-1 rounded-md border text-[11px] ${styleMode === "hybrid" ? "border-amber-500 bg-amber-500/15 text-amber-600 dark:text-amber-400 font-semibold" : "border-[var(--studio-border)] opacity-70"}`}>
              {t("⚡ 同集节点切换（实拍 ↔ 二次元 3D）", "⚡ Mid-Episode Switch")}
            </button>
            <button type="button" onClick={() => setStyleMode("alt")} className={`px-2.5 py-1 rounded-md border text-[11px] ${styleMode === "alt" ? "border-violet-500 bg-violet-500/15 text-violet-500 font-semibold" : "border-[var(--studio-border)] opacity-70"}`}>
              {t("✨ 全片二次元 3D", "✨ Full 3D Anime")}
            </button>
          </div>
          {styleMode === "hybrid" && (
            <input
              value={switchTrigger || activeIp.styleSwitchTrigger || ""}
              onChange={(e) => setSwitchTrigger(e.target.value)}
              placeholder={t("固定切换节点规则（如：合体变身/共鸣附身期间切二次元 3D，结束后切回实拍）", "Fixed trigger rule...")}
              className="ui-input text-xs"
            />
          )}
        </div>
      )}

      {activeIp && (
        <div className="rounded-lg border border-[var(--studio-border)] p-3 space-y-2.5 text-xs">
          {!memberIds.length && <p className="text-xs">{activeIp.members.length ? "请先选择演员。" : "可从原作角色卡点击「＋ 演员库」，单独加入演员。"}</p>}
          <div className="flex flex-wrap items-center gap-1.5">
            <span className="text-[11px] font-semibold text-[var(--studio-muted)]">{t("快捷资产组合预设：", "Quick Presets:")}</span>
            {IP_ASSET_PRESETS.map((pr) => (
              <button key={pr.id} type="button" title={pr.tip} onClick={() => applyPreset(activeIp, pr.id)} className="ui-btn px-2 py-0.5 text-[11px]">
                {pr.label}
              </button>
            ))}
          </div>

          <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
            <div className="space-y-1">
              <div className="font-semibold text-[11px]">{t("① 参演人物（自动带锁定图+声纹）", "① Cast Members")}</div>
              <div className="flex flex-wrap gap-1">
                {activeIp.members.map((m) => (
                  <button key={m.id} type="button" onClick={() => toggle(memberIds, m.id, setMemberIds)} className={`px-2 py-0.5 rounded border text-[11px] ${memberIds.includes(m.id) ? "border-[var(--studio-accent)] bg-[var(--studio-accent)]/15 font-semibold" : "border-[var(--studio-border)] opacity-55"}`}>
                    {m.stageName || m.name}{m.voiceAudioRel ? " 🎙" : ""}
                  </button>
                ))}
              </div>
              {activeIp.members.filter(m => memberIds.includes(m.id)).map(m => (
                <label key={m.id} className="flex items-center gap-2 text-xs">
                  <span className="shrink-0">{m.stageName || m.name} 饰</span>
                  <input className="ui-input text-xs" placeholder={`本色出演 · ${m.name}`} value={roles[ipId + "/" + m.id] ?? ""}
                    onChange={e => setRoles({ ...roles, [ipId + "/" + m.id]: e.target.value })} />
                </label>
              ))}
              {memberIds.some(id => roles[ipId + "/" + id]?.trim()) && <p className="text-xs text-[var(--studio-warn)]">新角色沿用演员形象、声纹与表演习惯。本剧不带入原世界背景、招牌场景和道具。</p>}
            </div>

            <div className="space-y-1">
              <div className="font-semibold text-[11px]">{t("② 熟悉招牌场景（可选）", "② Signature Scenes")}</div>
              <div className="flex flex-wrap gap-1">
                {(activeIp.signatureScenes ?? []).map((sc) => (
                  <button key={sc.id} type="button" onClick={() => toggle(sceneIds, sc.id, setSceneIds)} className={`px-2 py-0.5 rounded border text-[11px] ${sceneIds.includes(sc.id) ? "border-sky-500 bg-sky-500/15 font-semibold" : "border-[var(--studio-border)] opacity-55"}`}>
                    {sc.name}
                  </button>
                ))}
                {(activeIp.signatureScenes ?? []).length === 0 && <span className="text-[11px] text-[var(--studio-muted)]">无预设场景（自由展开新场景）</span>}
              </div>
            </div>

            <div className="space-y-1">
              <div className="font-semibold text-[11px]">{t("③ 标志武器 / 专属道具（可选）", "③ Signature Props / Weapons")}</div>
              <div className="flex flex-wrap gap-1">
                {(activeIp.signatureProps ?? []).map((pr) => (
                  <button key={pr.id} type="button" onClick={() => toggle(propIds, pr.id, setPropIds)} className={`px-2 py-0.5 rounded border text-[11px] ${propIds.includes(pr.id) ? "border-emerald-500 bg-emerald-500/15 font-semibold" : "border-[var(--studio-border)] opacity-55"}`}>
                    {pr.name}
                  </button>
                ))}
                {(activeIp.signatureProps ?? []).length === 0 && <span className="text-[11px] text-[var(--studio-muted)]">无预设道具</span>}
              </div>
            </div>

            <div className="space-y-1">
              <div className="font-semibold text-[11px]">{t("④ 实物商品 / 孵化周边（永久防去重）", "④ Hero Products / Merch")}</div>
              <div className="flex flex-wrap gap-1">
                {activeIp.heroProducts.map((p) => (
                  <button key={p.id} type="button" onClick={() => toggle(productIds, p.id, setProductIds)} className={`px-2 py-0.5 rounded border text-[11px] ${productIds.includes(p.id) ? "border-amber-500 bg-amber-500/15 font-semibold" : "border-[var(--studio-border)] opacity-55"}`}>
                    {p.name}
                  </button>
                ))}
                {activeIp.heroProducts.length === 0 && <span className="text-[11px] text-[var(--studio-muted)]">可在 IP 资产库上传商品实图</span>}
              </div>
            </div>
          </div>
        </div>
      )}

      <div className="grid grid-cols-1 sm:grid-cols-3 gap-2.5">
        <div>
          <label className="block text-[11px] font-semibold mb-1">{t("微故事字数", "Story Length")}</label>
          <select value={targetChars} onChange={(e) => setTargetChars(Number(e.target.value))} className="ui-input text-xs">
            <option value={600}>600 字（30–45s 短片）</option>
            <option value={800}>800 字（60s 单元故事）</option>
            <option value={1200}>1200 字（90s 深度反转）</option>
          </select>
        </div>
        <div>
          <label className="block text-[11px] font-semibold mb-1">{t("成片总时长", "Total Duration")}</label>
          <select value={targetSec} onChange={(e) => setTargetSec(Number(e.target.value))} className="ui-input text-xs">
            <option value={30}>30 秒</option>
            <option value={45}>45 秒</option>
            <option value={60}>60 秒</option>
            <option value={90}>90 秒</option>
          </select>
        </div>
        <div>
          <label className="block text-[11px] font-semibold mb-1">{t("故事主体预算秒（可选，默认同总时长）", "Story Budget (s)")}</label>
          <input type="number" min={5} max={targetSec} value={storyBudgetSec} onChange={(e) => setStoryBudgetSec(e.target.value)} placeholder={`留空同总时长 ${targetSec}s`} className="ui-input text-xs w-full" />
        </div>
      </div>

      <div className="flex flex-wrap items-center gap-3 text-xs">
        <span className="font-semibold text-[11px] text-[var(--studio-muted)]">{t("草稿声音约束：", "Sound Rules:")}</span>
        <label className="inline-flex items-center gap-1"><input type="checkbox" checked={noDialogue} onChange={(e) => setNoDialogue(e.target.checked)} />无对白（允自然声）</label>
        <label className="inline-flex items-center gap-1"><input type="checkbox" checked={noCharacterVoice} onChange={(e) => setNoCharacterVoice(e.target.checked)} />无角色发声</label>
        <label className="inline-flex items-center gap-1"><input type="checkbox" checked={noNarration} onChange={(e) => setNoNarration(e.target.checked)} />无旁白</label>
        <label className="inline-flex items-center gap-1"><input type="checkbox" checked={noSfx} onChange={(e) => setNoSfx(e.target.checked)} />无音效</label>
      </div>

      <div>
        <label className="block text-xs font-semibold mb-1">{t("本集活动 / 推广主题灵感（2–3 句话即可，由引擎写成完整故事）", "Episode / Promo Spark")}</label>
        <textarea
          rows={3}
          value={idea}
          onChange={(e) => setIdea(e.target.value)}
          placeholder={t("例如：除夕，守塔人值最后一班岗。邮递员带来一封寄出二十年的信，落款却是守塔人自己。", "Describe the story or product twist...")}
          className="ui-textarea text-xs"
        />
      </div>

      <div className="flex flex-wrap items-center gap-2">
        <button
          type="button"
          disabled={busy || !slug.trim() || !idea.trim()}
          onClick={() => onCreateDraftBrief(buildZeroChapterCampaignBrief({
            slug, activeIp, storyType, idea, memberIds, roles, targetChars, targetSec,
            storyBudgetSec: storyBudgetSec.trim() ? Number(storyBudgetSec) : null,
            sound: { noDialogue, noCharacterVoice, noNarration, noSfx },
            contentLanguage,
          }))}
          className="ui-btn ui-btn--primary px-4 py-2 text-xs"
        >
          <span>{t("📝 零章建活动草稿（0 费用，授权默认待确认）", "Create 0-Chapter Brief Draft (No LLM)")}</span>
        </button>
        {storyType !== "copy_only" && (
          <button
            type="button"
            disabled={busy || !activeIp || (!!activeIp.members.length && !memberIds.length) || !idea.trim()}
            onClick={() => onLaunch({
              slug,
              ipId,
              storyType,
              episodeIdea: idea.trim(),
              selectedMemberIds: memberIds,
              roleNames: Object.fromEntries(memberIds.filter(id => roles[ipId + "/" + id]?.trim()).map(id => [id, roles[ipId + "/" + id].trim()])),
              selectedSceneIds: sceneIds,
              selectedPropIds: propIds,
              selectedProductIds: productIds,
              targetStoryChars: targetChars,
              targetDurationSec: targetSec,
              enabledSkillIds: selectedSkillIds,
              contentLanguage,
              visualStyleMode: styleMode,
              styleSwitchTrigger: styleMode === "hybrid" ? (switchTrigger || activeIp?.styleSwitchTrigger || "") : "",
            })}
            className="ui-btn px-4 py-2 text-xs"
          >
            <Sparkles className="w-3.5 h-3.5" />
            <span>{t("✨ 直接快速成稿（旧一键流）", "Quick Generate Chapter 1")}</span>
          </button>
        )}
      </div>
    </div>
  );
};
