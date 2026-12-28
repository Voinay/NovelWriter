/**
 * VaultGallery.tsx —— IP 资产库画廊主视图（最近使用横列、海报/头像网格、搜索分组与空状态）。
 *
 * 边界说明：纯展示组件，不含 IPC、状态管理、搜索框、添加按钮或书架跳转；
 * 嵌入外部滚动容器使用。卡片主点击区与独立 action 按钮严格分离为兄弟节点，禁止嵌套按钮。
 */

import React from "react";
import { Check, Clock, Film, Search, Sparkles, UserRound, Users } from "lucide-react";

import { VaultArt } from "./VaultArt";

export type GalleryItem = {
  key: string;
  kind: "work" | "actor" | "role";
  title: string;
  subtitle: string;
  image?: string;
  selected?: boolean;
  action?: string;
};

export interface VaultGalleryProps {
  items: GalleryItem[];
  recent: GalleryItem[];
  searching: boolean;
  tab: "shows" | "actors";
  onOpen: (item: GalleryItem) => void;
  onAction: (item: GalleryItem) => void;
}

const KIND_META: Record<
  GalleryItem["kind"],
  { label: string; badgeToken: string; icon: React.ComponentType<{ className?: string }> }
> = {
  role: { label: "角色", badgeToken: "var(--studio-warn)", icon: Sparkles },
  actor: { label: "演员", badgeToken: "var(--studio-success)", icon: UserRound },
  work: { label: "作品", badgeToken: "var(--studio-accent)", icon: Film },
};

const SEARCH_ORDER: GalleryItem["kind"][] = ["role", "actor", "work"];

const cardSurfaceClass = (selected?: boolean) =>
  [
    "group/card relative flex flex-col overflow-hidden rounded-xl border transition-all duration-150 motion-reduce:transition-none",
    selected
      ? "border-[var(--studio-accent)] bg-[var(--studio-accent-soft)]"
      : "border-[var(--studio-border)] bg-[var(--studio-surface)] hover:border-[var(--studio-border-strong)]",
  ].join(" ");

const cardStyle = (selected?: boolean): React.CSSProperties | undefined =>
  selected
    ? { boxShadow: "0 0 0 1px color-mix(in srgb, var(--studio-accent) 45%, transparent), 0 6px 18px color-mix(in srgb, var(--studio-accent) 12%, transparent)" }
    : undefined;

const focusCls =
  "cursor-pointer border-0 bg-transparent text-left focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-[var(--studio-accent)]";

const KindTag: React.FC<{ kind: GalleryItem["kind"] }> = ({ kind }) => {
  const meta = KIND_META[kind];
  return (
    <span
      className="inline-flex shrink-0 items-center rounded-md px-1.5 py-0.5 text-[10.5px] font-medium leading-none"
      style={{ backgroundColor: `color-mix(in srgb, ${meta.badgeToken} 13%, transparent)`, color: meta.badgeToken }}
    >
      {meta.label}
    </span>
  );
};

const SelectedPill: React.FC<{ compact?: boolean }> = ({ compact = false }) => (
  <span
    className={`inline-flex shrink-0 items-center gap-1 rounded-full bg-[var(--studio-accent)] font-medium leading-none text-[var(--studio-accent-contrast)] shadow-sm ${
      compact ? "h-4.5 w-4.5 justify-center p-0" : "px-2 py-1 text-[10.5px]"
    }`}
  >
    <Check className="h-3 w-3" strokeWidth={2.5} />
    {!compact && <span>已选</span>}
  </span>
);

const RowCard: React.FC<{
  item: GalleryItem;
  compact?: boolean;
  onOpen: (item: GalleryItem) => void;
  onAction: (item: GalleryItem) => void;
}> = ({ item, compact = false, onOpen, onAction }) => {
  const actionLabel = item.action?.trim() ?? "";
  return (
    <article
      style={cardStyle(item.selected)}
      className={`${cardSurfaceClass(item.selected)} flex-row items-stretch ${compact ? "w-[216px] shrink-0" : ""}`}
    >
      <button
        type="button"
        onClick={() => onOpen(item)}
        aria-pressed={item.selected ? true : undefined}
        className={`${focusCls} flex min-w-0 flex-1 items-center rounded-l-xl ${compact ? "gap-2.5 p-2" : "gap-3 p-2.5"}`}
      >
        <div className={`relative shrink-0 overflow-hidden rounded-lg ${compact ? "h-14 w-11" : "h-16 w-12"}`}>
          <VaultArt kind={item.kind} title={item.title} subtitle={item.subtitle} image={item.image} variant="thumb" className="h-full w-full" />
          {item.selected && <span className="absolute right-0.5 top-0.5"><SelectedPill compact /></span>}
        </div>
        <div className="min-w-0 flex-1 space-y-1">
          <div className={`flex min-w-0 items-center ${compact ? "gap-1.5" : "gap-2"}`}>
            <KindTag kind={item.kind} />
            <span className={`truncate font-[family-name:var(--font-serif)] font-semibold text-[var(--studio-text)] ${compact ? "text-[13px]" : "text-[14px]"}`}>
              {item.title}
            </span>
            {!compact && item.selected && <span className="ml-auto hidden sm:inline-flex"><SelectedPill /></span>}
          </div>
          {item.subtitle && (
            <div className={compact ? "truncate text-[11px] text-[var(--studio-text-muted)]" : "line-clamp-2 break-words text-[12px] leading-snug text-[var(--studio-text-secondary)]"}>
              {item.subtitle}
            </div>
          )}
        </div>
      </button>
      {actionLabel && (
        <div className={`flex shrink-0 items-center border-l border-[var(--studio-border)] ${compact ? "px-1.5" : "px-3"}`}>
          <button
            type="button"
            onClick={() => onAction(item)}
            className={`ui-btn ui-btn--sm ${compact ? "ui-btn--ghost px-2 py-1 text-[11px]" : "text-[11.5px]"} ${!compact && item.selected ? "ui-btn--primary" : ""}`}
          >
            {actionLabel}
          </button>
        </div>
      )}
    </article>
  );
};

const PosterCard: React.FC<{
  item: GalleryItem;
  showKindTag: boolean;
  onOpen: (item: GalleryItem) => void;
  onAction: (item: GalleryItem) => void;
}> = ({ item, showKindTag, onOpen, onAction }) => {
  const actionLabel = item.action?.trim() ?? "";
  return (
    <article style={cardStyle(item.selected)} className={`${cardSurfaceClass(item.selected)} h-full`}>
      <button
        type="button"
        onClick={() => onOpen(item)}
        aria-pressed={item.selected ? true : undefined}
        className={`${focusCls} flex flex-1 flex-col rounded-t-xl p-0`}
      >
        <div className="relative aspect-[3/4] w-full overflow-hidden border-b border-[var(--studio-border)]">
          <VaultArt
            kind={item.kind}
            title={item.title}
            subtitle={item.subtitle}
            image={item.image}
            variant={item.kind === "work" ? "poster" : "portrait"}
            className="h-full w-full"
          />
          {showKindTag && (
            <span className="absolute left-2 top-2 rounded-md border border-[var(--studio-border)] bg-[var(--studio-surface)]/90 px-0.5 py-0.5 shadow-sm backdrop-blur-[2px]">
              <KindTag kind={item.kind} />
            </span>
          )}
          {item.selected && <span className="absolute right-2 top-2"><SelectedPill /></span>}
        </div>
        <div className="flex flex-1 flex-col gap-1 px-3 py-2.5">
          <div className="line-clamp-1 break-words font-[family-name:var(--font-serif)] text-[14px] font-semibold leading-snug text-[var(--studio-text)]">
            {item.title}
          </div>
          {item.subtitle && (
            <div className="line-clamp-2 break-words text-[11.5px] leading-relaxed text-[var(--studio-text-muted)]">
              {item.subtitle}
            </div>
          )}
        </div>
      </button>
      {actionLabel && (
        <div className="border-t border-[var(--studio-border)] px-2.5 py-2">
          <button
            type="button"
            onClick={() => onAction(item)}
            className={`ui-btn ui-btn--sm w-full justify-center text-[11.5px] ${item.selected ? "ui-btn--primary" : ""}`}
          >
            {actionLabel}
          </button>
        </div>
      )}
    </article>
  );
};

const EmptyState: React.FC<{ searching: boolean; tab: "shows" | "actors" }> = ({ searching, tab }) => {
  const Icon = searching ? Search : tab === "shows" ? Film : Users;
  const heading = searching ? "库内没有匹配的档案" : tab === "shows" ? "尚未收录作品 IP" : "暂无演员档案";
  const hint = searching
    ? "试试搜索角色名、艺名或作品标题。"
    : tab === "shows"
      ? "主动收录的作品会陈列在此，方便翻阅设定、角色与素材。"
      : "新建或从作品角色签约后，即可跨剧查看履历与邀约。";
  return (
    <div className="flex flex-col items-center justify-center rounded-2xl border border-dashed border-[var(--studio-border-strong)] bg-[var(--studio-elevated)]/45 px-6 py-14 text-center">
      <div className="mb-3.5 flex h-12 w-12 items-center justify-center rounded-2xl border border-[var(--studio-border)] bg-[var(--studio-surface)] text-[var(--studio-text-muted)]">
        <Icon className="h-5 w-5" strokeWidth={1.75} />
      </div>
      <div className="font-[family-name:var(--font-serif)] text-base font-semibold text-[var(--studio-text)]">{heading}</div>
      <p className="mt-1.5 max-w-sm text-xs leading-relaxed text-[var(--studio-text-muted)]">{hint}</p>
    </div>
  );
};

/** IP 资产库画廊：非搜索模式展示「最近使用」横列与海报/头像网格，搜索模式按角色/演员/作品分组。 */
export const VaultGallery: React.FC<VaultGalleryProps> = ({ items, recent, searching, tab, onOpen, onAction }) => {
  if (searching) {
    if (items.length === 0) return <EmptyState searching tab={tab} />;
    return (
      <div className="space-y-6">
        {SEARCH_ORDER.map((kind) => {
          const group = items.filter((item) => item.kind === kind);
          if (group.length === 0) return null;
          const meta = KIND_META[kind];
          const GroupIcon = meta.icon;
          return (
            <section key={kind} aria-label={meta.label} className="space-y-2.5">
              <div className="flex items-center gap-2 border-b border-[var(--studio-border)] pb-2">
                <span
                  className="inline-flex h-5 w-5 items-center justify-center rounded-md"
                  style={{ backgroundColor: `color-mix(in srgb, ${meta.badgeToken} 14%, transparent)`, color: meta.badgeToken }}
                >
                  <GroupIcon className="h-3.5 w-3.5" />
                </span>
                <h3 className="m-0 font-[family-name:var(--font-serif)] text-sm font-semibold text-[var(--studio-text)]">{meta.label}</h3>
                <span className="ui-badge text-[10.5px]">{group.length}</span>
              </div>
              <div className="grid grid-cols-1 gap-2.5 lg:grid-cols-2">
                {group.map((item) => (
                  <RowCard key={item.key} item={item} onOpen={onOpen} onAction={onAction} />
                ))}
              </div>
            </section>
          );
        })}
      </div>
    );
  }

  return (
    <div className="space-y-6">
      {recent.length > 0 && (
        <section aria-label="最近使用" className="space-y-2.5">
          <div className="flex items-center gap-2">
            <Clock className="h-3.5 w-3.5 text-[var(--studio-text-muted)]" />
            <h3 className="m-0 text-xs font-semibold tracking-wide text-[var(--studio-text-secondary)]">最近使用</h3>
            <span className="text-[11px] text-[var(--studio-text-muted)]">{recent.length}</span>
          </div>
          <div className="ui-scroll flex gap-2.5 overflow-x-auto pb-1.5">
            {recent.map((item) => (
              <RowCard key={item.key} item={item} compact onOpen={onOpen} onAction={onAction} />
            ))}
          </div>
        </section>
      )}
      {items.length === 0 ? (
        <EmptyState searching={false} tab={tab} />
      ) : (
        <section
          aria-label={tab === "shows" ? "作品 IP 列表" : "演员名录"}
          className="grid grid-cols-[repeat(auto-fill,minmax(164px,1fr))] gap-3.5"
        >
          {items.map((item) => (
            <PosterCard
              key={item.key}
              item={item}
              showKindTag={item.kind === "role" || (tab === "shows" && item.kind !== "work")}
              onOpen={onOpen}
              onAction={onAction}
            />
          ))}
        </section>
      )}
    </div>
  );
};
