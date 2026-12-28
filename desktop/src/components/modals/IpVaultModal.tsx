/**
 * IpVaultModal.tsx —— 全局「IP 资产库（IP Vault）」管理弹窗（跨项目复用角色、家庭/伴生体与真实商品图）。
 */

import React, { useCallback, useEffect, useState } from "react";
import { ArrowUpRight, Plus, Star, X } from "lucide-react";

import { useI18n } from "../../i18n";
import { ipVaultService } from "../../services/ipVaultService";
import { useStudioStore } from "../../store/useStudioStore";

import { CastDirectory } from "../fitting/CastDirectory";
import { FittingRoom } from "../fitting/FittingRoom";
import { SignActor } from "../fitting/SignActor";
import { IpVaultEditorPane } from "./IpVaultEditorPane";

import type { IpMediaKind, IpProfile } from "../../types";

const emptyProfile = (): IpProfile => ({
  id: "",
  name: "",
  englishName: "",
  tagline: "",
  visualStyle: "",
  altVisualStyle: "",
  styleSwitchTrigger: "",
  worldHook: "",
  personalityContrast: "",
  catchphrase: "",
  redLines: "禁穿越/重生/逆袭/霸总/封建迷信/硬广叫卖",
  members: [],
  signatureScenes: [],
  signatureProps: [],
  heroProducts: [],
  createdAt: "",
  updatedAt: "",
});

export const IpVaultModal: React.FC = () => {
  const open = useStudioStore((s) => s.ipVaultModalOpen);
  const setOpen = useStudioStore((s) => s.setIpVaultModalOpen);
  const activeDetail = useStudioStore((s) => s.activeDetail);
  const pushToast = useStudioStore((s) => s.pushToast);
  const { t } = useI18n();

  const entry = useStudioStore(s => s.vaultEntry);
  const [member, targetMember] = useState<string>();
  const [editing, edit] = useState(false);
  const [room, setRoom] = useState(false);
  const [profiles, setProfiles] = useState<IpProfile[]>([]);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [draft, setDraft] = useState<IpProfile>(emptyProfile());
  const [thumbs, setThumbs] = useState<Record<string, string>>({});
  const [saving, setSaving] = useState(false);
  const [generatingMerch, setGeneratingMerch] = useState(false);
  const [importName, setImportName] = useState("");

  const hydrateThumbs = useCallback(async (list: IpProfile[]) => {
    const rels = new Set<string>();
    for (const ip of list) {
      for (const m of ip.members) {
        if (m.refImageRel) rels.add(m.refImageRel);
        if (m.altRefImageRel) rels.add(m.altRefImageRel);
      }
      for (const s of ip.signatureScenes ?? []) if (s.refImageRel) rels.add(s.refImageRel);
      for (const pr of ip.signatureProps ?? []) if (pr.refImageRel) rels.add(pr.refImageRel);
      for (const p of ip.heroProducts) if (p.refImageRel) rels.add(p.refImageRel);
    }
    const entries = await Promise.all(
      Array.from(rels).map(async (rel) => {
        try {
          return [rel, await ipVaultService.readMediaDataUrl(rel)] as const;
        } catch {
          return null;
        }
      }),
    );
    const map: Record<string, string> = {};
    for (const item of entries) if (item) map[item[0]] = item[1];
    setThumbs(map);
  }, []);

  const reload = useCallback(async (preferId?: string | null) => {
    try {
      const list = await ipVaultService.listProfiles();
      setProfiles(list);
      if (editing || entry === "edit") void hydrateThumbs(list);
      const target = list.find((x) => x.id === (preferId ?? selectedId)) ?? list[0] ?? null;
      if (target) {
        setSelectedId(target.id);
        setDraft(target);
      } else {
        setSelectedId(null);
        setDraft(emptyProfile());
      }
    } catch (e) {
      pushToast("error", e instanceof Error ? e.message : String(e));
    }
  }, [hydrateThumbs, pushToast, selectedId, editing, entry]);

  useEffect(() => {
    if (open) {
      targetMember(undefined);
      setRoom(false);
      edit(entry === "edit");
      void reload();
    }
  }, [open]); // eslint-disable-line react-hooks/exhaustive-deps

  if (!open) return null;

  const isPersisted = Boolean(selectedId && profiles.some((x) => x.id === selectedId));
  const currentChars = activeDetail?.styledAssets?.character_sheets ?? [];

  const handleSave = async () => {
    if (!draft.name.trim()) {
      pushToast("error", t("请先填写 IP 名称", "Please enter an IP name"));
      return;
    }
    setSaving(true);
    try {
      const next = await ipVaultService.saveProfile(draft);
      setProfiles(next);
      const saved = next.find((x) => x.id === draft.id) ?? next[0];
      if (saved) {
        setSelectedId(saved.id);
        setDraft(saved);
      }
      void hydrateThumbs(next);
      pushToast("success", t("已保存常驻 IP 档案", "IP profile saved"));
    } catch (e) {
      pushToast("error", e instanceof Error ? e.message : String(e));
    } finally {
      setSaving(false);
    }
  };

  const handleDelete = async () => {
    if (!selectedId) return;
    setSaving(true);
    try {
      const next = await ipVaultService.deleteProfile(selectedId);
      setProfiles(next);
      const fallback = next[0] ?? null;
      setSelectedId(fallback?.id ?? null);
      setDraft(fallback ?? emptyProfile());
      pushToast("info", t("已删除 IP 档案", "IP deleted"));
    } catch (e) {
      pushToast("error", e instanceof Error ? e.message : String(e));
    } finally {
      setSaving(false);
    }
  };

  const handleUploadMedia = async (kind: IpMediaKind, targetId: string, fileName: string, dataUrl: string) => {
    if (!selectedId) return;
    try {
      const next = await ipVaultService.uploadMedia(selectedId, kind, targetId, fileName, dataUrl);
      setProfiles(next);
      const updated = next.find((x) => x.id === selectedId);
      if (updated) setDraft(updated);
      void hydrateThumbs(next);
      pushToast("success", kind === "member_voice" ? t("已锁定参考声纹音频", "Reference voice locked") : t("已锁定上传参考图", "Reference image uploaded"));
    } catch (e) {
      pushToast("error", e instanceof Error ? e.message : String(e));
    }
  };

  const handleImportWholeNovel = async () => {
    const slug = activeDetail?.overview.slug;
    if (!slug) return;
    setSaving(true);
    try {
      const next = await ipVaultService.importProjectToVault(slug, importName || activeDetail?.overview.seriesTitle);
      setProfiles(next);
      if (next[0]) { setSelectedId(next[0].id); setDraft(next[0]); }
      void hydrateThumbs(next);
      setImportName("");
      pushToast("success", t("已按当前小说一键沉淀整套人物/场景/道具/声纹到 IP 资产库！", "Imported novel universe to IP Vault!"));
    } catch (e) {
      pushToast("error", e instanceof Error ? e.message : String(e));
    } finally { setSaving(false); }
  };

  const handleGenerateMerch = async (ideaHint: string) => {
    if (!selectedId) return;
    setGeneratingMerch(true);
    try {
      const next = await ipVaultService.generateMerchConcept(selectedId, ideaHint);
      setProfiles(next);
      const updated = next.find((x) => x.id === selectedId);
      if (updated) setDraft(updated);
      pushToast("success", t("已生成周边企划与三视图提示词", "Merch concept generated"));
    } catch (e) {
      pushToast("error", e instanceof Error ? e.message : String(e));
    } finally {
      setGeneratingMerch(false);
    }
  };

  const dirty = isPersisted && JSON.stringify(draft) !== JSON.stringify(profiles.find(p => p.id === selectedId));
  const directory = <CastDirectory profiles={profiles} reload={reload} onEdit={(ip, memberId) => {
    targetMember(memberId);
    setSelectedId(ip?.id ?? null);
    setDraft(ip ?? emptyProfile());
    void hydrateThumbs(ip ? [ip] : []);
    edit(true);
  }}/>;
  const library = <div className={editing ? "hidden" : "contents"}>{directory}</div>;
  if (!editing) return <>{library}</>;
  if (room && selectedId) return <>{library}<FittingRoom ipId={selectedId} title={draft.name} onClose={() => { setRoom(false); void reload(selectedId); }} /></>;

  return (<>{library}
    <div className="fixed inset-0 z-50 bg-black/50 backdrop-blur-[2px] flex items-center justify-center p-4">
      <div className="ui-card w-full max-w-5xl h-[86vh] flex flex-col overflow-hidden shadow-2xl">
        <div className="flex items-center justify-between px-5 py-3.5 border-b border-[var(--studio-border)]">
          <div className="flex items-center gap-2">
            <button className="ui-btn px-2 py-1 text-xs" disabled={saving || generatingMerch}
              onClick={() => { if (dirty) { setDraft(profiles.find(p => p.id === selectedId)!); } edit(false); }}>
              {dirty ? "放弃修改并返回" : "返回 IP 资产库"}</button>
            {isPersisted && !member && <button className="ui-btn ui-btn--primary px-3 py-1 text-xs" disabled={dirty || saving} onClick={() => setRoom(true)}>{dirty ? "保存后定妆" : "进入定妆室"}</button>}
            <Star className="w-4 h-4 text-amber-500" />
            <span className="font-semibold text-sm">{member ? "编辑演员档案" : t("IP 设定与素材", "Global IP Vault (1 IP → N Stories & Commercials)")}</span>
          </div>
          <button type="button" onClick={() => setOpen(false)} className="ui-btn p-1.5">
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="flex-1 min-h-0 flex">
          {entry === "edit" && <aside className="w-64 shrink-0 border-r border-[var(--studio-border)] p-3 flex flex-col gap-2 overflow-y-auto">
            <button
              type="button"
              onClick={() => { setSelectedId(null); setDraft(emptyProfile()); }}
              className="ui-btn ui-btn--primary w-full justify-center py-1.5 text-xs"
            >
              <Plus className="w-3.5 h-3.5" />
              <span>{t("新建常驻 IP", "New IP Profile")}</span>
            </button>

            <div className="space-y-1.5 mt-1">
              {profiles.map((ip) => (
                <button
                  key={ip.id}
                  type="button"
                  onClick={() => { setSelectedId(ip.id); setDraft(ip); }}
                  className={`w-full text-left px-3 py-2 rounded-lg border text-xs transition ${
                    selectedId === ip.id
                      ? "border-[var(--studio-accent)] bg-[var(--studio-accent)]/10 font-semibold"
                      : "border-transparent hover:bg-[var(--studio-muted-bg)]"
                  }`}
                >
                  <div className="truncate">{ip.name}</div>
                  <div className="text-[10px] text-[var(--studio-muted)] mt-0.5">
                    {ip.members.length}人 · {(ip.signatureScenes ?? []).length}景 · {(ip.signatureProps ?? []).length}器 · {ip.heroProducts.length}品
                  </div>
                </button>
              ))}
              {profiles.length === 0 && (
                <div className="text-[11px] text-[var(--studio-muted)] p-2">
                  {t("暂无常驻 IP，点上方新建或从现有作品晋升角色。", "No IPs yet. Create one or promote a character.")}
                </div>
              )}
            </div>

            {activeDetail && currentChars.length > 0 && (
              <div className="mt-auto pt-3 border-t border-[var(--studio-border)] space-y-2">
                <div className="space-y-1">
                  <div className="text-[10px] font-semibold text-[var(--studio-text-secondary)]">
                    {t("按当前小说整本收录为 IP 宇宙：", "Import whole novel as IP:")}
                  </div>
                  <input
                    value={importName}
                    onChange={(e) => setImportName(e.target.value)}
                    placeholder={activeDetail.overview.seriesTitle || t("自定义 IP 名称", "Custom IP name")}
                    className="ui-input py-1 px-2 text-[11px]"
                  />
                  <button
                    type="button"
                    disabled={saving || dirty}
                    onClick={() => void handleImportWholeNovel()}
                    className="ui-btn ui-btn--primary w-full justify-center py-1 text-[11px]"
                  >
                    <ArrowUpRight className="w-3 h-3" />
                    <span>{t("整本收录（人物+场景+道具+声纹）", "Import Full Cast/Scenes/Props")}</span>
                  </button>
                </div>
                <SignActor slug={activeDetail.overview.slug} profiles={profiles} roles={currentChars}
                  disabled={dirty || saving} onSigned={(id) => void reload(id)} />
              </div>
            )}
          </aside>}

          <IpVaultEditorPane memberId={member}
            draft={draft}
            thumbs={thumbs}
            saving={saving}
            generatingMerch={generatingMerch}
            isPersisted={isPersisted}
            onChange={setDraft}
            onSave={() => void handleSave()}
            onDelete={() => void handleDelete()}
            onUploadMedia={(k, id, fn, url) => void handleUploadMedia(k, id, fn, url)}
            onGenerateMerch={(h) => void handleGenerateMerch(h)}
          />
        </div>
      </div>
    </div></>
  );
};
