/**
 * IpVaultWorldAssetsSection.tsx —— IP 资产库中「招牌常驻场景」与「标志武器/专属道具」分组管理区。
 */

import React from "react";
import { Plus, Trash2, Upload } from "lucide-react";

import { useI18n } from "../../i18n";
import { readFileAsDataUrl } from "../../services/ipVaultService";

import type { IpMediaKind, IpProfile, IpSignatureProp, IpSignatureScene } from "../../types";

interface Props {
  draft: IpProfile;
  thumbs: Record<string, string>;
  isPersisted: boolean;
  onChange: (next: IpProfile) => void;
  onUploadMedia: (kind: IpMediaKind, targetId: string, fileName: string, dataUrl: string) => void;
}

export const IpVaultWorldAssetsSection: React.FC<Props> = ({
  draft,
  thumbs,
  isPersisted,
  onChange,
  onUploadMedia,
}) => {
  const { t } = useI18n();
  const scenes = draft.signatureScenes ?? [];
  const propsList = draft.signatureProps ?? [];

  const pickFile = async (kind: IpMediaKind, id: string, e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    e.target.value = "";
    if (!file) return;
    onUploadMedia(kind, id, file.name, await readFileAsDataUrl(file));
  };

  const patchScene = (idx: number, patch: Partial<IpSignatureScene>) =>
    onChange({ ...draft, signatureScenes: scenes.map((s, i) => (i === idx ? { ...s, ...patch } : s)) });

  const patchProp = (idx: number, patch: Partial<IpSignatureProp>) =>
    onChange({ ...draft, signatureProps: propsList.map((p, i) => (i === idx ? { ...p, ...patch } : p)) });

  return (
    <>
      <div className="space-y-2.5 pt-2 border-t border-[var(--studio-border)]">
        <div className="flex items-center justify-between">
          <span className="text-xs font-semibold">
            {t(`招牌常驻场景（${scenes.length} · 如玻璃木屋/阳光小屋，推广或番外按需勾选）`, `Signature Scenes (${scenes.length})`)}
          </span>
          <button
            type="button"
            onClick={() => onChange({
              ...draft,
              signatureScenes: [...scenes, {
                id: `scn-${String(scenes.length + 1).padStart(2, "0")}`,
                name: "", placeType: "内景", timeOfDay: "深夜", spatialNotes: "",
              }],
            })}
            className="ui-btn px-2 py-1 text-[11px]"
          >
            <Plus className="w-3 h-3" /><span>{t("新增场景", "Add Scene")}</span>
          </button>
        </div>

        <div className="space-y-2">
          {scenes.map((sc, idx) => (
            <div key={sc.id || idx} className="ui-card p-2.5 space-y-2">
              <div className="flex items-start gap-2.5">
                <div className="w-14 h-12 rounded-md overflow-hidden shrink-0 border border-[var(--studio-border)] bg-[var(--studio-muted-bg)] flex items-center justify-center">
                  {sc.refImageRel && thumbs[sc.refImageRel] ? (
                    <img src={thumbs[sc.refImageRel]} alt={sc.name} className="w-full h-full object-cover" />
                  ) : (
                    <span className="text-[9px] text-[var(--studio-muted)]">{t("场景图", "Scene")}</span>
                  )}
                </div>
                <div className="flex-1 grid grid-cols-3 gap-1.5">
                  <input value={sc.name} onChange={(e) => patchScene(idx, { name: e.target.value })} placeholder={t("场景名", "Scene name")} className="ui-input text-xs" />
                  <input value={sc.placeType} onChange={(e) => patchScene(idx, { placeType: e.target.value })} placeholder={t("内景/外景", "Int/Ext")} className="ui-input text-xs" />
                  <input value={sc.timeOfDay} onChange={(e) => patchScene(idx, { timeOfDay: e.target.value })} placeholder={t("时段", "Time")} className="ui-input text-xs" />
                </div>
                <div className="flex items-center gap-1">
                  {isPersisted && (
                    <label className="ui-btn px-2 py-1 text-[11px] cursor-pointer">
                      <Upload className="w-3 h-3" /><span>{t("传图", "Img")}</span>
                      <input type="file" accept="image/png,image/jpeg,image/webp" className="hidden" onChange={(e) => void pickFile("scene", sc.id, e)} />
                    </label>
                  )}
                  <button type="button" onClick={() => onChange({ ...draft, signatureScenes: scenes.filter((_, i) => i !== idx) })} className="ui-btn px-1.5 py-1 text-rose-500">
                    <Trash2 className="w-3 h-3" />
                  </button>
                </div>
              </div>
              <input value={sc.spatialNotes} onChange={(e) => patchScene(idx, { spatialNotes: e.target.value })} placeholder={t("空间陈设与标志氛围描述", "Spatial layout & lighting notes")} className="ui-input text-xs" />
            </div>
          ))}
        </div>
      </div>

      <div className="space-y-2.5 pt-2 border-t border-[var(--studio-border)]">
        <div className="flex items-center justify-between">
          <span className="text-xs font-semibold">
            {t(`标志武器 / 随身专属道具（${propsList.length} · 如指向麦/胶片机/本命武器）`, `Signature Props & Weapons (${propsList.length})`)}
          </span>
          <button
            type="button"
            onClick={() => onChange({
              ...draft,
              signatureProps: [...propsList, {
                id: `sigp-${String(propsList.length + 1).padStart(2, "0")}`,
                name: "", ownerName: "", isWeapon: false, description: "",
              }],
            })}
            className="ui-btn px-2 py-1 text-[11px]"
          >
            <Plus className="w-3 h-3" /><span>{t("新增道具/武器", "Add Prop")}</span>
          </button>
        </div>

        <div className="space-y-2">
          {propsList.map((pr, idx) => (
            <div key={pr.id || idx} className="ui-card p-2.5 space-y-2">
              <div className="flex items-start gap-2.5">
                <div className="w-12 h-12 rounded-md overflow-hidden shrink-0 border border-[var(--studio-border)] bg-[var(--studio-muted-bg)] flex items-center justify-center">
                  {pr.refImageRel && thumbs[pr.refImageRel] ? (
                    <img src={thumbs[pr.refImageRel]} alt={pr.name} className="w-full h-full object-cover" />
                  ) : (
                    <span className="text-[9px] text-[var(--studio-muted)]">{t("道具图", "Prop")}</span>
                  )}
                </div>
                <div className="flex-1 grid grid-cols-3 gap-1.5">
                  <input value={pr.name} onChange={(e) => patchProp(idx, { name: e.target.value })} placeholder={t("道具/武器名", "Prop name")} className="ui-input text-xs" />
                  <input value={pr.ownerName} onChange={(e) => patchProp(idx, { ownerName: e.target.value })} placeholder={t("所属角色", "Owner")} className="ui-input text-xs" />
                  <label className="flex items-center gap-1 text-[11px] cursor-pointer">
                    <input type="checkbox" checked={pr.isWeapon} onChange={(e) => patchProp(idx, { isWeapon: e.target.checked })} />
                    <span>{t("武器/法器", "Weapon")}</span>
                  </label>
                </div>
                <div className="flex items-center gap-1">
                  {isPersisted && (
                    <label className="ui-btn px-2 py-1 text-[11px] cursor-pointer">
                      <Upload className="w-3 h-3" /><span>{t("传图", "Img")}</span>
                      <input type="file" accept="image/png,image/jpeg,image/webp" className="hidden" onChange={(e) => void pickFile("prop", pr.id, e)} />
                    </label>
                  )}
                  <button type="button" onClick={() => onChange({ ...draft, signatureProps: propsList.filter((_, i) => i !== idx) })} className="ui-btn px-1.5 py-1 text-rose-500">
                    <Trash2 className="w-3 h-3" />
                  </button>
                </div>
              </div>
              <input value={pr.description} onChange={(e) => patchProp(idx, { description: e.target.value })} placeholder={t("外观材质与用途描述", "Appearance & material")} className="ui-input text-xs" />
            </div>
          ))}
        </div>
      </div>
    </>
  );
};
