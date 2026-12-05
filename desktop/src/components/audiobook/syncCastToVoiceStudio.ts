/**
 * syncCastToVoiceStudio.ts —— 自动将 ⑤ 有声工坊中出现但 ④ 角色音色库尚未建档的配角（如「中介」）同步落盘。
 */

import { saveVoiceCast } from "../../services/studioService";

import type { CharacterVoiceEntry, ProjectDetail } from "../../types";
import type { AudiobookCharacter, AudiobookLine } from "../../types/audiobook";

/** 检测并补建有声剧本中缺失于 ④ 角色音色面板的说话角色，返回新增角色名列表。 */
export async function syncMissingAudiobookSpeakers(
  detail: ProjectDetail,
  characters: AudiobookCharacter[],
  lines: AudiobookLine[],
  applyUpdatedDetail: (next: ProjectDetail, timestamp: number) => void,
): Promise<string[]> {
  const existing = detail.voiceCast?.characters ?? [];
  const existingNames = new Set(existing.map((c) => c.name.trim()));
  const missing: CharacterVoiceEntry[] = [];

  for (const ch of characters) {
    const name = ch.name.trim();
    if (!name || existingNames.has(name)) continue;
    if (ch.role === "narrator" || name === "旁白") continue;

    const isFemale = ch.gender === "female";
    const genderLabel = isFemale ? "女声" : "男声";
    const sample =
      lines.find((l) => l.speaker === name && !l.sfxOnly && l.text.trim().length >= 4)?.text.trim() ??
      `你好，我是${name}，这段用来定一下我的声音质感。`;
    const persona = ch.persona?.trim() || "自然口语声线，吐字清晰贴合人物身份";
    const cid = `char-ab-${existing.length + missing.length + 1}`;

    missing.push({
      character_id: cid,
      name,
      role: ch.role === "protagonist" ? "主角" : "纯发声配角（来自有声章节）",
      gender: ch.gender || "male",
      voice_only: true,
      dialect_tag: "中文·普通话",
      language_or_dialect: "中文·普通话",
      voice_design_prompt: `${genderLabel}，${persona}`,
      doubao_tts_2_0: {
        voice_id: isFemale
          ? "zh_female_shuangkuaisisi_emo_v2_mars_bigtts"
          : "zh_male_yangguangqingnian_emo_v2_mars_bigtts",
        voice_label: isFemale ? "爽快思思" : "清爽阳光青年",
        speed: 1.0,
      },
      minimax_speech_2_8: {
        voice_id: isFemale ? "female-chengshu" : "male-qn-qingse",
        voice_label: isFemale ? "成熟女声" : "青年男声",
        speed: 1.0,
        emotion: "neutral",
      },
      voice_samples: {
        primary_timbre: {
          clip_id: `voice-${cid}-timbre`,
          kind: "timbre",
          label: "主干参考声纹",
          minimax_emotion: "neutral",
          vocal_bracket: "（人声自然清晰，中文·普通话口音）",
          transcript: sample.slice(0, 60),
        },
        emotion_clips: [],
      },
    });
    existingNames.add(name);
  }

  if (missing.length === 0) return [];

  const { data, timestamp } = await saveVoiceCast(detail.overview.slug, {
    ...detail.voiceCast,
    narrator_enabled: detail.voiceCast?.narrator_enabled ?? true,
    characters: [...existing, ...missing],
  });
  applyUpdatedDetail(data, timestamp);
  return missing.map((m) => m.name);
}
