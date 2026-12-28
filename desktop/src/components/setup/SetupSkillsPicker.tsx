/**
 * SetupSkillsPicker.tsx —— 新建作品页内联「创作 Skills 选择器」（开书前即可直选，并显示各 Skill 生效环节）。
 */

import React, { useEffect, useState } from "react";

import { Check, Settings2, Star, Wand2 } from "lucide-react";

import { DirectorAdvisorCard } from "./DirectorAdvisorCard";
import { useI18n } from "../../i18n";
import { skillsService } from "../../services/skillsService";
import { useStudioStore } from "../../store/useStudioStore";

import type { CreationProfile, SkillSummary } from "../../types";

const SCOPE_LABELS: Record<string, string> = {
  premise: "立项/总纲",
  writing: "正文",
  rewrite: "润色/去AI",
  assets: "资产",
  storyboard: "分镜",
  all: "全流程",
};

interface SetupSkillsPickerProps {
  activeSlug?: string;
  selectedIds: string[];
  onChange: (nextIds: string[]) => void;
  disabled?: boolean;
  rawIdea?: string;
  profile?: CreationProfile;
  flavorIds?: string[];
  onApplyProfile?: (next: CreationProfile) => void;
}

export const SetupSkillsPicker: React.FC<SetupSkillsPickerProps> = ({
  activeSlug,
  selectedIds,
  onChange,
  disabled,
  rawIdea,
  profile,
  flavorIds,
  onApplyProfile,
}) => {
  const { t } = useI18n();
  const skillsModalOpen = useStudioStore((s) => s.skillsModalOpen);
  const setSkillsModalOpen = useStudioStore((s) => s.setSkillsModalOpen);
  const pushToast = useStudioStore((s) => s.pushToast);

  const [skills, setSkills] = useState<SkillSummary[]>([]);
  const [savingDefault, setSavingDefault] = useState(false);

  useEffect(() => {
    if (skillsModalOpen) return;
    let alive = true;
    void skillsService
      .listSkills(activeSlug || null)
      .then((list) => {
        if (!alive) return;
        setSkills(list);
        const initial = list
          .filter((sk) => (activeSlug ? sk.enabledForProject : sk.enabledByDefault))
          .map((sk) => sk.id);
        onChange(initial);
      })
      .catch(() => {});
    return () => {
      alive = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [activeSlug, skillsModalOpen]);

  const toggleSkill = (id: string) => {
    const next = selectedIds.includes(id)
      ? selectedIds.filter((x) => x !== id)
      : [...selectedIds, id];
    onChange(next);
    if (activeSlug) {
      void skillsService.setProjectEnabledSkills(activeSlug, next).catch(() => {});
    }
  };

  const handleSaveAsDefault = async () => {
    setSavingDefault(true);
    try {
      await skillsService.setDefaultEnabledSkills(selectedIds, activeSlug || null);
      pushToast("success", t(`已将当前 ${selectedIds.length} 个 Skills 设为新书默认启用`, `Saved ${selectedIds.length} default skills for new books`));
    } catch (err) {
      pushToast("error", err instanceof Error ? err.message : String(err));
    } finally {
      setSavingDefault(false);
    }
  };

  return (
    <div className="rounded-lg border border-[var(--studio-border)] bg-[var(--studio-elevated)] p-3 space-y-2">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-center gap-1.5">
          <Wand2 className="w-3.5 h-3.5 text-[var(--studio-accent)] shrink-0" />
          <span className="text-xs font-semibold">
            {t("本书启用的创作 Skills（按环节自动注入，可在右上角「日志」验证）", "Active Writing Skills for This Book")}
          </span>
          <span className="ui-badge text-[10.5px]">
            {t(`已选 ${selectedIds.length} 个`, `${selectedIds.length} selected`)}
          </span>
        </div>
        <div className="flex items-center gap-1.5 shrink-0">
          <button
            type="button"
            disabled={disabled || savingDefault}
            onClick={() => void handleSaveAsDefault()}
            className="ui-btn py-0.5 px-2 text-[11px]"
            title={t("把当前勾选保存为以后每本新书的默认 Skills", "Save current selection as default for future books")}
          >
            <Star className="w-3 h-3" /> {t("设为新书默认", "Save Default")}
          </button>
          <button
            type="button"
            onClick={() => setSkillsModalOpen(true)}
            className="ui-btn py-0.5 px-2 text-[11px]"
          >
            <Settings2 className="w-3 h-3" /> {t("管理 / 导入", "Manage")}
          </button>
        </div>
      </div>

      {profile && (
        <DirectorAdvisorCard
          rawIdea={rawIdea ?? ""}
          profile={profile}
          flavorIds={flavorIds ?? []}
          selectedSkillIds={selectedIds}
          onApplySkills={(ids) => {
            onChange(ids);
            if (activeSlug) void skillsService.setProjectEnabledSkills(activeSlug, ids).catch(() => {});
          }}
          onApplyProfile={onApplyProfile}
          disabled={disabled}
        />
      )}

      {skills.length === 0 ? (
        <p className="m-0 text-[11px] text-[var(--studio-text-muted)]">
          {t("未发现可用 Skills，点右侧「管理 / 导入」添加。", "No skills found.")}
        </p>
      ) : (
        <div className="flex flex-wrap gap-1.5">
          {skills.map((sk) => {
            const active = selectedIds.includes(sk.id);
            const scopeText = sk.scopes.map((s) => SCOPE_LABELS[s] ?? s).join("·");
            return (
              <button
                key={sk.id}
                type="button"
                disabled={disabled}
                onClick={() => toggleSkill(sk.id)}
                title={`${sk.description || sk.name}\n生效环节：${scopeText}`}
                className={`inline-flex items-center gap-1 rounded-md border px-2 py-1 text-[11px] transition-colors cursor-pointer ${
                  active
                    ? "border-[var(--studio-accent)] bg-[var(--studio-accent)]/12 text-[var(--studio-text-primary)] font-semibold"
                    : "border-[var(--studio-border)] bg-[var(--studio-surface)] text-[var(--studio-text-secondary)] hover:border-[var(--studio-accent)]/50"
                }`}
              >
                {active && <Check className="w-3 h-3 text-[var(--studio-accent)] shrink-0" />}
                <span>{sk.name}</span>
                <span className="text-[10px] opacity-70">[{scopeText}]</span>
              </button>
            );
          })}
        </div>
      )}
    </div>
  );
};
