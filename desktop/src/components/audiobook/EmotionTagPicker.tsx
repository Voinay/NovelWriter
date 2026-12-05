/**
 * EmotionTagPicker.tsx —— 角色表演情绪标签中英双语模糊搜索多选组件（支持内置 18 项 + 回车自定义英文标签）。
 */

import React, { useEffect, useRef, useState } from "react";

import { Plus, Smile, X } from "lucide-react";

import { EMOTION_TAG_CATALOG, formatEmotionLabel } from "../../constants/emotionTags";

interface EmotionTagPickerProps {
  tags: string[];
  disabled?: boolean;
  onChange: (nextTags: string[]) => void;
}

export const EmotionTagPicker: React.FC<EmotionTagPickerProps> = ({ tags, disabled, onChange }) => {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const boxRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!open) return;
    const onDocClick = (e: MouseEvent) => {
      if (boxRef.current && !boxRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    document.addEventListener("mousedown", onDocClick);
    return () => document.removeEventListener("mousedown", onDocClick);
  }, [open]);

  if (disabled) return null;

  const q = query.trim().toLowerCase();
  const filtered = EMOTION_TAG_CATALOG.filter((item) => {
    if (!q) return true;
    const hay = `${item.id} ${item.zh} ${item.group} ${item.example} ${item.keywords}`.toLowerCase();
    return hay.includes(q);
  });

  const addTag = (rawId: string) => {
    const clean = rawId.trim().toLowerCase().replace(/^\[|\]$/g, "");
    if (!clean || tags.includes(clean)) {
      setQuery("");
      setOpen(false);
      return;
    }
    const next = [...tags, clean].slice(0, 2);
    onChange(next);
    setQuery("");
    setOpen(false);
  };

  const removeTag = (id: string) => {
    onChange(tags.filter((t) => t !== id));
  };

  const canAddCustom =
    q.length >= 2 &&
    q.length <= 24 &&
    /^[a-z0-9 _-]+$/i.test(q) &&
    !EMOTION_TAG_CATALOG.some((t) => t.id === q);

  return (
    <div ref={boxRef} className="relative">
      <div className="flex flex-wrap items-center gap-1">
        {tags.map((t) => (
          <span
            key={t}
            className="inline-flex items-center gap-1 px-1.5 py-0.5 rounded bg-[var(--studio-accent-soft)] border border-[var(--studio-accent)] text-[10.5px] text-[var(--studio-accent)] font-medium"
          >
            <span>{formatEmotionLabel(t)}</span>
            <button
              type="button"
              onClick={() => removeTag(t)}
              className="hover:opacity-70 cursor-pointer inline-flex items-center"
              title="移除该情绪标签"
            >
              <X className="w-2.5 h-2.5" />
            </button>
          </span>
        ))}

        {tags.length < 2 && (
          <div className="inline-flex items-center gap-1 flex-1 min-w-[130px]">
            <Smile className="w-3 h-3 text-[var(--studio-text-muted)] shrink-0" />
            <input
              value={query}
              onFocus={() => setOpen(true)}
              onChange={(e) => {
                setQuery(e.target.value);
                setOpen(true);
              }}
              onKeyDown={(e) => {
                if (e.key === "Enter") {
                  e.preventDefault();
                  if (filtered.length > 0 && !canAddCustom) {
                    addTag(filtered[0].id);
                  } else if (canAddCustom) {
                    addTag(q);
                  }
                } else if (e.key === "Escape") {
                  setOpen(false);
                }
              }}
              placeholder={tags.length === 0 ? "选情绪/输中英文搜索（如 笑/怒/chuckle）" : "+ 再加1个情绪"}
              className="ui-input text-[10.5px] py-0.5 px-1.5 flex-1 min-w-0"
            />
          </div>
        )}
      </div>

      {open && tags.length < 2 && (
        <div className="absolute left-0 top-full mt-1 z-30 w-80 max-h-60 overflow-y-auto rounded-lg border border-[var(--studio-border)] bg-[var(--studio-surface)] shadow-lg p-1.5 space-y-1 text-[11px]">
          {filtered.map((item) => {
            const selected = tags.includes(item.id);
            return (
              <button
                key={item.id}
                type="button"
                disabled={selected}
                onClick={() => addTag(item.id)}
                className={`w-full text-left px-2 py-1.5 rounded flex flex-col gap-0.5 cursor-pointer transition ${
                  selected
                    ? "opacity-45 bg-[var(--studio-elevated)]"
                    : "hover:bg-[var(--studio-elevated)]"
                }`}
              >
                <div className="flex items-center justify-between gap-2">
                  <span className="font-semibold text-[var(--studio-text)]">
                    {item.zh} <span className="font-mono text-[10px] text-[var(--studio-accent)]">[{item.id}]</span>
                  </span>
                  <span className="text-[9.5px] text-[var(--studio-text-muted)]">{item.group}</span>
                </div>
                <span className="text-[10px] text-[var(--studio-text-muted)]">{item.example}</span>
              </button>
            );
          })}

          {canAddCustom && (
            <button
              type="button"
              onClick={() => addTag(q)}
              className="w-full text-left px-2 py-1.5 rounded border border-dashed border-[var(--studio-accent)] text-[var(--studio-accent)] hover:bg-[var(--studio-accent-soft)] flex items-center gap-1 cursor-pointer"
            >
              <Plus className="w-3 h-3" />
              <span>使用自定义英文标签：[{q}]</span>
            </button>
          )}

          {filtered.length === 0 && !canAddCustom && (
            <div className="px-2 py-2 text-[10.5px] text-[var(--studio-text-muted)]">
              未匹配到内置情绪；可直接输入英文标签（如 chuckle / sigh）按回车添加。
            </div>
          )}
        </div>
      )}
    </div>
  );
};
