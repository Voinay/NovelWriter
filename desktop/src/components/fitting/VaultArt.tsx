/**
 * VaultArt.tsx —— IP 资产库纯展示封面与头像组件（数据 URL 渲染 + 双主题文字封面兜底）。
 *
 * 边界说明：仅消费已加载的 image data URL 与标题元数据，无 IPC、无磁盘读取、无硬编码主题色；
 * 当 image 缺失或解码失败时，按条目类型与标题哈希生成宣纸浅色 / 玄墨深色自适应的精致文字封面。
 */

import React, { useState } from "react";

export type VaultArtKind = "work" | "actor" | "role";

export interface VaultArtProps {
  kind: VaultArtKind;
  title: string;
  subtitle?: string;
  image?: string;
  variant?: "poster" | "portrait" | "thumb";
  className?: string;
}

const KIND_STAMP: Record<VaultArtKind, { zh: string; mark: string; token: string }> = {
  work: { zh: "作品档案", mark: "作", token: "var(--studio-accent)" },
  actor: { zh: "演职名录", mark: "演", token: "var(--studio-success)" },
  role: { zh: "剧中角色", mark: "角", token: "var(--studio-warn)" },
};

const WASH_MIXES = [
  { primary: "var(--studio-accent)", secondary: "var(--studio-elevated)", pPct: 18, sPct: 92 },
  { primary: "var(--studio-success)", secondary: "var(--studio-elevated)", pPct: 16, sPct: 90 },
  { primary: "var(--studio-warn)", secondary: "var(--studio-elevated)", pPct: 17, sPct: 90 },
  { primary: "var(--studio-accent)", secondary: "var(--studio-surface)", pPct: 24, sPct: 86 },
  { primary: "var(--studio-text)", secondary: "var(--studio-elevated)", pPct: 10, sPct: 94 },
] as const;

function pickToneIndex(seed: string): number {
  let hash = 0;
  for (let i = 0; i < seed.length; i += 1) {
    hash = (hash * 31 + seed.charCodeAt(i)) >>> 0;
  }
  return hash % WASH_MIXES.length;
}

function firstDisplayChar(raw: string, fallback: string): string {
  const cleaned = raw.trim().replace(/^[《「『【"'(\s]+/, "");
  if (!cleaned) return fallback;
  return Array.from(cleaned)[0] ?? fallback;
}

function buildCoverStyle(kind: VaultArtKind, title: string): React.CSSProperties {
  const idx = pickToneIndex(`${kind}:${title}`);
  const tone = WASH_MIXES[idx];
  const anchor = KIND_STAMP[kind].token;
  return {
    background: [
      `radial-gradient(circle at 82% 18%, color-mix(in srgb, ${anchor} 22%, transparent), transparent 58%)`,
      `linear-gradient(155deg, color-mix(in srgb, ${tone.primary} ${tone.pPct}%, var(--studio-surface)) 0%, ${tone.secondary} 100%)`,
    ].join(", "),
  };
}

/** 展示已加载的封面/定妆图，缺图时渲染双主题自适应文字封面。 */
export const VaultArt: React.FC<VaultArtProps> = ({
  kind,
  title,
  subtitle,
  image,
  variant = "poster",
  className = "",
}) => {
  const [failedSrc, setFailedSrc] = useState<string | null>(null);
  const src = image && image !== failedSrc ? image : undefined;
  const meta = KIND_STAMP[kind];
  const initial = firstDisplayChar(title, meta.mark);
  const isThumb = variant === "thumb";
  const isWork = kind === "work";
  const objectFit = isWork ? "object-cover object-center" : "object-cover object-top";

  if (src) {
    return (
      <div
        className={`relative overflow-hidden bg-[var(--studio-elevated)] ${className}`}
      >
        <img
          src={src}
          alt={title}
          loading="lazy"
          decoding="async"
          onError={() => setFailedSrc(image ?? null)}
          className={`block h-full w-full ${objectFit} transition-transform duration-300 motion-reduce:transition-none group-hover/card:scale-[1.03]`}
        />
        <span
          aria-hidden="true"
          className="pointer-events-none absolute inset-0"
          style={{
            boxShadow:
              "inset 0 0 0 1px color-mix(in srgb, var(--studio-text) 8%, transparent)",
          }}
        />
      </div>
    );
  }

  return (
    <div
      style={buildCoverStyle(kind, title)}
      className={`relative overflow-hidden select-none text-[var(--studio-text)] ${className}`}
    >
      {/* 精细内框线，增强剧目海报与定妆档案卡片质感 */}
      <span
        aria-hidden="true"
        className={`pointer-events-none absolute rounded-[inherit] border ${
          isThumb ? "inset-1" : "inset-2"
        }`}
        style={{
          borderColor: `color-mix(in srgb, ${meta.token} ${isWork ? 28 : 20}%, var(--studio-border))`,
        }}
      />

      {/* 角色卡左侧竖脊线，帮助快速区分「角色」与「演员」 */}
      {kind === "role" && (
        <span
          aria-hidden="true"
          className="pointer-events-none absolute inset-y-0 left-0 w-1"
          style={{ backgroundColor: meta.token }}
        />
      )}

      {isThumb ? (
        <div className="relative flex h-full w-full items-center justify-center">
          <span
            className="font-[family-name:var(--font-serif)] text-lg font-semibold leading-none tracking-wide"
            style={{ color: `color-mix(in srgb, ${meta.token} 78%, var(--studio-text))` }}
          >
            {initial}
          </span>
        </div>
      ) : isWork ? (
        <div className="relative flex h-full w-full flex-col justify-between p-4">
          <div className="flex items-center justify-between gap-2">
            <span
              className="font-[family-name:var(--font-mono)] text-[10px] tracking-[0.14em]"
              style={{ color: `color-mix(in srgb, ${meta.token} 82%, var(--studio-text-secondary))` }}
            >
              {meta.zh}
            </span>
            <span
              aria-hidden="true"
              className="h-1.5 w-1.5 rounded-full"
              style={{ backgroundColor: meta.token }}
            />
          </div>

          <div className="space-y-2">
            <div
              className="h-px w-8"
              style={{ backgroundColor: `color-mix(in srgb, ${meta.token} 50%, var(--studio-border))` }}
            />
            <div className="font-[family-name:var(--font-serif)] text-[17px] font-semibold leading-snug tracking-wide line-clamp-3 break-words text-[var(--studio-text)]">
              {title}
            </div>
            {subtitle && (
              <div className="text-[11px] leading-relaxed line-clamp-2 text-[var(--studio-text-muted)]">
                {subtitle}
              </div>
            )}
          </div>
        </div>
      ) : (
        <div className="relative flex h-full w-full flex-col items-center justify-center gap-2.5 p-4 text-center">
          <span
            className="font-[family-name:var(--font-mono)] text-[9.5px] tracking-[0.16em]"
            style={{ color: `color-mix(in srgb, ${meta.token} 85%, var(--studio-text-muted))` }}
          >
            {meta.zh}
          </span>
          <div
            className={`flex h-16 w-16 items-center justify-center border font-[family-name:var(--font-serif)] text-3xl font-semibold leading-none ${
              kind === "actor" ? "rounded-full" : "rounded-xl"
            }`}
            style={{
              borderColor: `color-mix(in srgb, ${meta.token} 42%, var(--studio-border))`,
              backgroundColor: `color-mix(in srgb, var(--studio-surface) 72%, transparent)`,
              color: `color-mix(in srgb, ${meta.token} 82%, var(--studio-text))`,
            }}
          >
            {initial}
          </div>
          <div className="max-w-full font-[family-name:var(--font-serif)] text-sm font-semibold leading-snug line-clamp-2 break-words px-1">
            {title}
          </div>
        </div>
      )}
    </div>
  );
};
