/**
 * StoryBibleDrawer.tsx —— 全局常驻「作品设定与规则抽屉」（任何工作区随时可呼出编辑）。
 */

import React, { useEffect, useState } from "react";

import { BookMarked, Plus, RefreshCw, Save, Trash2, X } from "lucide-react";

import { BibleRulesTab } from "./BibleRulesTab";

import { useI18n } from "../../i18n";
import { saveStoryBibleAndSettings } from "../../services/studioService";
import { useStudioStore } from "../../store/useStudioStore";

import type { CreationProfile, RollingLedger, StoryBible } from "../../types";

type DrawerTab = "rules" | "characters" | "ledger";

export const StoryBibleDrawer: React.FC = () => {
  const open = useStudioStore((s) => s.bibleDrawerOpen);
  const setOpen = useStudioStore((s) => s.setBibleDrawerOpen);
  const activeDetail = useStudioStore((s) => s.activeDetail);
  const applyUpdatedDetail = useStudioStore((s) => s.applyUpdatedDetail);
  const setBibleUpdatedHint = useStudioStore((s) => s.setBibleUpdatedHint);
  const triggerCompileDrama = useStudioStore((s) => s.triggerCompileDrama);
  const setActiveStage = useStudioStore((s) => s.setActiveStage);
  const pushToast = useStudioStore((s) => s.pushToast);
  const { t } = useI18n();

  const [tab, setTab] = useState<DrawerTab>("rules");
  const [bible, setBible] = useState<StoryBible>({});
  const [profile, setProfile] = useState<CreationProfile | null>(null);
  const [ledger, setLedger] = useState<RollingLedger>({
    hard_continuity_facts: [],
    used_gags_and_plots_blacklist: [],
  });
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    if (open && activeDetail) {
      setBible(structuredClone(activeDetail.storyBible));
      setProfile(structuredClone(activeDetail.creationProfile));
      setLedger(
        structuredClone(
          activeDetail.latestLedger ?? {
            hard_continuity_facts: [],
            used_gags_and_plots_blacklist: [],
          },
        ),
      );
    }
  }, [open, activeDetail]);

  if (!open || !activeDetail || !profile) return null;

  const handleSave = async () => {
    setSaving(true);
    try {
      const { data, timestamp } = await saveStoryBibleAndSettings({
        slug: activeDetail.overview.slug,
        storyBible: bible,
        creationProfile: profile,
        ledgerOverride: ledger,
      });
      applyUpdatedDetail(data, timestamp);
      setBibleUpdatedHint(true);
      pushToast("success", "作品设定与规则已保存！后续续写与剧本重编将立即采用最新设定。");
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
    }
  };

  const chars = bible.characters ?? [];
  const facts = ledger.hard_continuity_facts ?? [];

  return (
    <div className="modal-backdrop justify-end p-0" role="dialog" aria-modal="true" aria-label="作品设定与规则抽屉">
      <div className="bg-[var(--studio-surface)] border-l border-[var(--studio-border)] w-full max-w-2xl h-full flex flex-col p-5 gap-4">
        <div className="flex items-center justify-between border-b border-[var(--studio-border)] pb-3 shrink-0">
          <div className="flex items-center gap-2">
            <BookMarked className="w-4 h-4 text-[var(--studio-accent)]" />
            <span className="serif-heading font-bold text-base">
              {t(
                `《${bible.series_title || activeDetail.overview.seriesTitle}》 · 全局设定与规则中枢`,
                `${bible.series_title || activeDetail.overview.seriesTitle} · Global Story Bible`,
              )}
            </span>
          </div>
          <button type="button" onClick={() => setOpen(false)} className="ui-btn ui-btn--ghost p-1">
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="ui-tabs shrink-0" role="tablist">
          <button type="button" role="tab" aria-selected={tab === "rules"} onClick={() => setTab("rules")} className="ui-tab">
            <span>{t("① 语种·基调·红线", "① Language, Tone & Rules")}</span>
          </button>
          <button type="button" role="tab" aria-selected={tab === "characters"} onClick={() => setTab("characters")} className="ui-tab">
            <span>{t(`② 原著角色设定 (${chars.length})`, `② Core Cast (${chars.length})`)}</span>
          </button>
          <button type="button" role="tab" aria-selected={tab === "ledger"} onClick={() => setTab("ledger")} className="ui-tab">
            <span>{t(`③ 防吃书连续性账本 (${facts.length})`, `③ Continuity Ledger (${facts.length})`)}</span>
          </button>
        </div>

        <div className="ui-scroll flex-1 space-y-4 pr-1 text-xs">
          {tab === "rules" && (
            <BibleRulesTab
              bible={bible}
              profile={profile}
              onChangeBible={setBible}
              onChangeProfile={setProfile}
            />
          )}

          {tab === "characters" && (
            <div className="space-y-2.5">
              <div className="flex justify-end">
                <button
                  type="button"
                  onClick={() =>
                    setBible({
                      ...bible,
                      characters: [
                        ...chars,
                        { name: "新角色", role: "配角", vivid_traits: "鲜明外观与性格反差", speech_style: "独特口癖" },
                      ],
                    })
                  }
                  className="ui-btn text-xs"
                >
                  <Plus className="w-3.5 h-3.5" /> 添加角色
                </button>
              </div>
              {chars.map((c, i) => (
                <div key={i} className="ui-card p-3 space-y-2">
                  <div className="flex items-center gap-2">
                    <input
                      value={c.name}
                      onChange={(e) => {
                        const next = [...chars];
                        next[i] = { ...c, name: e.target.value };
                        setBible({ ...bible, characters: next });
                      }}
                      className="ui-input text-xs font-semibold w-36"
                    />
                    <input
                      value={c.role}
                      onChange={(e) => {
                        const next = [...chars];
                        next[i] = { ...c, role: e.target.value };
                        setBible({ ...bible, characters: next });
                      }}
                      className="ui-input text-xs flex-1"
                    />
                    <button
                      type="button"
                      onClick={() => setBible({ ...bible, characters: chars.filter((_, idx) => idx !== i) })}
                      className="ui-btn ui-btn--ghost p-1"
                    >
                      <Trash2 className="w-3.5 h-3.5 text-[var(--studio-danger)]" />
                    </button>
                  </div>
                  <textarea
                    rows={2}
                    value={c.vivid_traits}
                    onChange={(e) => {
                      const next = [...chars];
                      next[i] = { ...c, vivid_traits: e.target.value };
                      setBible({ ...bible, characters: next });
                    }}
                    className="ui-textarea text-xs"
                  />
                  <input
                    value={c.speech_style}
                    onChange={(e) => {
                      const next = [...chars];
                      next[i] = { ...c, speech_style: e.target.value };
                      setBible({ ...bible, characters: next });
                    }}
                    placeholder="说话腔调与口头禅"
                    className="ui-input text-xs"
                  />
                </div>
              ))}
            </div>
          )}

          {tab === "ledger" && (
            <div className="space-y-3">
              <div>
                <label className="block font-semibold mb-1">不可违背硬事实锚点（每行一条）</label>
                <textarea
                  rows={8}
                  value={(ledger.hard_continuity_facts ?? []).join("\n")}
                  onChange={(e) =>
                    setLedger({
                      ...ledger,
                      hard_continuity_facts: e.target.value.split(/\r?\n/).map((s) => s.trim()).filter(Boolean),
                    })
                  }
                  className="ui-textarea text-xs"
                />
              </div>
              <div>
                <label className="block font-semibold mb-1">禁止重复老包袱黑名单（每行一条）</label>
                <textarea
                  rows={5}
                  value={(ledger.used_gags_and_plots_blacklist ?? []).join("\n")}
                  onChange={(e) =>
                    setLedger({
                      ...ledger,
                      used_gags_and_plots_blacklist: e.target.value.split(/\r?\n/).map((s) => s.trim()).filter(Boolean),
                    })
                  }
                  className="ui-textarea text-xs"
                />
              </div>
            </div>
          )}
        </div>

        <div className="pt-3 border-t border-[var(--studio-border)] flex flex-wrap items-center justify-between gap-2 shrink-0">
          <div className="flex items-center gap-2">
            {activeDetail.chapterIndex.length > 0 && (
              <button
                type="button"
                onClick={() => {
                  setOpen(false);
                  void triggerCompileDrama();
                }}
                className="ui-btn text-xs"
              >
                <RefreshCw className="w-3.5 h-3.5" />
                <span>{t("按新设定重刷剧本/声画", "Recompile Drama Pack")}</span>
              </button>
            )}
            <button
              type="button"
              onClick={() => {
                setOpen(false);
                setActiveStage("script");
              }}
              className="ui-btn text-xs"
            >
              <span>{t("去剧本台单集重编", "Go to Script Studio")}</span>
            </button>
          </div>

          <button type="button" disabled={saving} onClick={() => void handleSave()} className="ui-btn ui-btn--primary">
            <Save className="w-3.5 h-3.5" />
            <span>{saving ? t("保存中...", "Saving...") : t("保存设定与规则", "Save Story Bible")}</span>
          </button>
        </div>
      </div>
    </div>
  );
};
