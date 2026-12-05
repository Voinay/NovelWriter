/**
 * emotionTags.ts —— Fish Audio / 豆包 Seed-TTS 3.0 通用中英双语角色表演与情绪标签目录。
 */

export interface EmotionTagOption {
  id: string;
  zh: string;
  group: string;
  example: string;
  keywords: string;
}

export const EMOTION_TAG_CATALOG: EmotionTagOption[] = [
  // 平静与轻声
  { id: "calm", zh: "平静克制", group: "平静与轻声", example: "冷静陈述、律师公事公办、淡定回应", keywords: "pingjing 冷静 淡定 克制 客观" },
  { id: "soft tone", zh: "轻声温柔", group: "平静与轻声", example: "安慰对方、低声细语、遗言/内心独白", keywords: "wenrou 温柔 轻柔 柔和 内心 独白 遗言" },
  { id: "whispering", zh: "压低耳语", group: "平静与轻声", example: "悄悄话、怕被听见、紧张潜行", keywords: "eryu 悄悄话 小声 气声 潜行 whisper" },
  { id: "serious", zh: "严肃郑重", group: "平静与轻声", example: "警告、立规矩、交代重要事情", keywords: "yansu 严肃 郑重 认真 警告" },

  // 笑声与松弛
  { id: "chuckle", zh: "轻笑/憋笑", group: "笑声与松弛", example: "嘴角一勾、轻嗤一声、略带调侃地笑", keywords: "qingxiao 轻笑 憋笑 偷笑 坏笑 嘿嘿 笑" },
  { id: "laughing", zh: "笑着说/大笑", group: "笑声与松弛", example: "边笑边讲、爽朗大笑、老板假客气笑三声", keywords: "xiaozheshuo 大笑 欢笑 爽朗 开心 laugh" },
  { id: "sarcastic", zh: "阴阳嘲讽", group: "笑声与松弛", example: "挖苦、冷笑吐槽、话里有话", keywords: "chaofeng 嘲讽 阴阳怪气 冷笑 挖苦 吐槽" },
  { id: "excited", zh: "激动兴奋", group: "笑声与松弛", example: "惊喜发现、振奋、语调上扬", keywords: "jidong 激动 兴奋 惊喜 开心 雀跃" },

  // 紧张与惊愕
  { id: "nervous", zh: "紧张不安", group: "紧张与惊愕", example: "忐忑、心虚、试探发问", keywords: "jinzhang 紧张 不安 心虚 忐忑 慌" },
  { id: "surprised", zh: "惊讶诧异", group: "紧张与惊愕", example: "意外愣住、啊？短促惊呼", keywords: "jingya 惊讶 诧异 吃惊 意外 啊" },
  { id: "gasp", zh: "倒吸凉气", group: "紧张与惊愕", example: "猛地吓一跳、突然看见异象", keywords: "daoxi 倒吸 惊呼 吓一跳 抽气" },
  { id: "panicked", zh: "惊慌失措", group: "紧张与惊愕", example: "吓坏了、语无伦次、突发危机", keywords: "jinghuang 惊慌 慌张 害怕 恐惧" },
  { id: "hurried", zh: "急促催促", group: "紧张与惊愕", example: "火急火燎、快跑、催人办事", keywords: "jicu 急促 催促 着急 赶时间" },

  // 情绪爆发与低落
  { id: "angry", zh: "愤怒生气", group: "爆发与低落", example: "发火、质问、吵架、外婆骂人", keywords: "fennu 生气 发火 愤怒 骂人 怒" },
  { id: "shouting", zh: "大声喊叫", group: "爆发与低落", example: "隔空呼喊、急迫大吼、情绪爆发", keywords: "hanjiao 喊叫 大喊 大吼 咆哮 叫" },
  { id: "sad", zh: "难过低落", group: "爆发与低落", example: "委屈、失落、怀念逝者", keywords: "nanguo 难过 悲伤 委屈 失落 伤心" },
  { id: "sigh", zh: "轻叹无奈", group: "爆发与低落", example: "叹一口气、认命、无语感慨", keywords: "tanqi 叹气 无奈 唉 疲惫" },
  { id: "sob", zh: "哽咽啜泣", group: "爆发与低落", example: "强忍眼泪、哭腔说话", keywords: "gengye 哽咽 哭腔 哭 啜泣" },
];

export function formatEmotionLabel(tagId: string): string {
  const low = tagId.trim().toLowerCase();
  const hit = EMOTION_TAG_CATALOG.find(
    (t) =>
      t.id === low ||
      (low === "whisper" && t.id === "whispering") ||
      (low === "laugh" && t.id === "laughing"),
  );
  return hit ? `${hit.zh} [${hit.id}]` : `[${tagId}]`;
}
