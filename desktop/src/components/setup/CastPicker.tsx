/** 立项只配置本剧戏路。选人与演员履历共用资产库，避免两个不同的搜索入口。 */
import { useStudioStore } from "../../store/useStudioStore";
import type { IpProfile, LaunchCast } from "../../types";

interface CastPickerProps {
  profiles: IpProfile[];
  value: LaunchCast[];
  onChange: (next: LaunchCast[]) => void;
  disabled: boolean;
}

/** 角色本人不允许同时设置成新角色戏路。 */
export function CastPicker({ profiles, value, onChange, disabled }: CastPickerProps) {
  const projects = useStudioStore(s => s.projects);
  const metaById = new Map(profiles.flatMap(p => p.members.map(m => [m.actorId, { profileName: p.name }] as const)));
  const duplicateNames = new Set(value.filter(a => value.some(b => a !== b && a.stageName === b.stageName)).map(a => a.stageName));
  const shortActorId = (id: string) => id.slice(-6);
  const removeActor = (actorId: string) => {
    if (!disabled) onChange(value.filter((item) => item.actorId !== actorId));
  };

  const updateActor = (actorId: string, patch: Partial<Pick<LaunchCast, "writeForActor" | "direction">>) => {
    if (!disabled) onChange(value.map((item) => (item.actorId === actorId ? { ...item, ...patch } : item)));
  };

  return (
    <fieldset disabled={disabled} className="border-0 m-0 p-0 min-w-0 space-y-3">
      {value.length === 0 ? (
        <p className="m-0 text-xs text-[var(--studio-text-muted)]">
          尚未选择演员。可跨 IP 点选或整班加入；不选也可直接开书。
        </p>
      ) : (
        <div className="ui-scroll max-h-72 space-y-2">
          {value.map((item) => {
            const meta = metaById.get(item.actorId);
            const source = item.originalRole && "slug" in item.originalRole ? item.originalRole.slug : undefined;
            const roleBook = source && (projects.find(p => p.slug === source)?.seriesTitle || source);
            const showId = duplicateNames.has(item.stageName) || !meta;
            const needsDirection = item.writeForActor && !item.direction.trim();
            return (
              <div
                key={item.actorId}
                className="rounded-lg border border-[var(--studio-border)] bg-[var(--studio-surface)] p-3 space-y-2"
              >
                <div className="flex flex-wrap items-center gap-2">
                  <strong className="text-xs text-[var(--studio-text)]" title={item.actorId}>{item.stageName}</strong>
                  <span className={meta ? "ui-badge text-[11px]" : "ui-badge ui-badge--warn text-[11px]"}>
                    {meta ? roleBook || meta.profileName : "未在当前库"}
                  </span>
                  {showId && (
                    <span className="font-mono text-[11px] text-[var(--studio-text-muted)]" title={item.actorId}>
                      #{shortActorId(item.actorId)}
                    </span>
                  )}
                  {item.originalRole ? <span className="ui-badge">{item.originalRole.name}本人 · 保留原作身份</span> :
                  <div className="ui-tabs" role="tablist" aria-label={`${item.stageName}参与方式`}>
                    {[false, true].map((writeMode) => (
                      <button
                        key={String(writeMode)}
                        type="button"
                        role="tab"
                        disabled={disabled}
                        aria-selected={item.writeForActor === writeMode}
                        onClick={() => updateActor(item.actorId, { writeForActor: writeMode })}
                        className="ui-tab"
                      >
                        {writeMode ? "为演员写戏" : "只选角"}
                      </button>
                    ))}
                  </div>}
                  <button
                    type="button"
                    disabled={disabled}
                    aria-label={`移除 ${item.stageName}`}
                    onClick={() => removeActor(item.actorId)}
                    className="ui-btn ui-btn--sm ui-btn--ghost ml-auto"
                  >
                    移除
                  </button>
                </div>

                {item.writeForActor ? (
                  <div className="space-y-1">
                    <div className="flex items-center justify-between gap-2 text-[11.5px]">
                      <label htmlFor={`cast-dir-${item.actorId}`} className="text-[var(--studio-text-secondary)]">
                        本剧戏路（仅此段传给作者，不带旧作经历与声纹）
                      </label>
                      <span className="text-[11px] text-[var(--studio-text-muted)]">{item.direction.length}/240</span>
                    </div>
                    <textarea
                      id={`cast-dir-${item.actorId}`}
                      rows={2}
                      maxLength={240}
                      disabled={disabled}
                      value={item.direction}
                      onChange={(e) => updateActor(item.actorId, { direction: e.target.value })}
                      placeholder="写明希望这位演员在本剧呈现的状态或动作戏路..."
                      className="ui-textarea text-xs"
                    />
                    {needsDirection && (
                      <p className="m-0 text-[11px] text-[var(--studio-warn)]">
                        已选“为演员写戏”，请补充本剧戏路后再生成。
                      </p>
                    )}
                  </div>
                ) : null}
              </div>
            );
          })}
        </div>
      )}
    </fieldset>
  );
}
