/**
 * AddVoiceSpeakerBar.tsx —— ④ 多语种音色库手动新增纯发声角色（如电话老板/中介/画外音，不污染视觉画图卡）。
 */

import React, { useState } from "react";

import { Plus } from "lucide-react";

import type { CharacterVoiceEntry } from "../../types";

interface AddVoiceSpeakerBarProps {
  existingNames: Set<string>;
  nextIndex: number;
  onAdd: (entry: CharacterVoiceEntry) => void;
}

export const AddVoiceSpeakerBar: React.FC<AddVoiceSpeakerBarProps> = ({
  existingNames,
  nextIndex,
  onAdd,
}) => {
  const [name, setName] = useState("");
  const [gender, setGender] = useState<"male" | "female">("male");

  const handleCreate = () => {
    const clean = name.trim();
    if (!clean || existingNames.has(clean)) return;
    const isFemale = gender === "female";
    const cid = `char-vo-${nextIndex}`;
    onAdd({
      character_id: cid,
      name: clean,
      role: "纯发声配角（手动新增）",
      gender,
      voice_only: true,
      dialect_tag: "中文·普通话",
      language_or_dialect: "中文·普通话",
      voice_design_prompt: `${isFemale ? "青年女性女声" : "青年男性男声"}，自然口语声线，吐字清晰贴合人物身份`,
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
          transcript: `你好，我是${clean}，这段台词用来定一下我的声音质感。`,
        },
        emotion_clips: [],
      },
    });
    setName("");
  };

  return (
    <div className="inline-flex items-center gap-1.5">
      <input
        value={name}
        onChange={(e) => setName(e.target.value)}
        onKeyDown={(e) => { if (e.key === "Enter") handleCreate(); }}
        placeholder="新增纯发声配角（如中介/电话老板）"
        className="ui-input py-0.5 px-2 text-[11px] w-48"
      />
      <select
        value={gender}
        onChange={(e) => setGender(e.target.value as "male" | "female")}
        className="ui-select py-0.5 px-1.5 text-[11px] w-14"
      >
        <option value="male">男</option>
        <option value="female">女</option>
      </select>
      <button
        type="button"
        disabled={!name.trim() || existingNames.has(name.trim())}
        onClick={handleCreate}
        className="ui-btn py-0.5 px-2 text-[11px]"
      >
        <Plus className="w-3 h-3" /> 新增发声角色
      </button>
    </div>
  );
};
