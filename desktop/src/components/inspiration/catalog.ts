/** Curated writing prompts. Examples and advice stay separate from user-authored text. */
import type { AdaptationGoal } from "../../types/adaptation";
import { examples } from "./examples";

type Translate = (zh: string, en: string) => string;

export function inspirationCatalog(t: Translate) {
  const topics = [
    { id: "story", name: t("故事","Story"), prompts: [
      [t("短篇故事","Short story"), t("从一个不寻常的小动作开始。结尾让人重新理解这个动作。","Open on an odd gesture. Give it a new meaning at the end."), "story"] as const,
      [t("长篇连载","Serial"), t("主角一直想要什么？今天发生了哪件事，让这条路变难了？","What lasting desire does today's obstacle complicate?"), "original"] as const,
      [t("睡前故事","Bedtime story"), t("用熟悉的声音或物件串联旅程，最后回到让孩子安心的地方。","Follow a familiar sound or object on a journey that ends somewhere safe."), "story"] as const,
    ] },
    { id: "life", name: t("日常","Everyday"), prompts: [
      [t("随手记","Journal"), t("从亲历的一刻写起，留下当时真实的一句话或一个细节。","Keep a detail or an actual remark from a moment you experienced."), "diary"] as const,
      [t("校园见闻","Campus life"), t("点出地点和亲眼看到的事，听来的部分单独交代。","Identify the place. Separate what you saw from what you heard."), "diary"] as const,
      [t("工作趣事","At work"), t("你和同事对同一句话各自是怎么理解的？","How did you and a colleague hear the same remark differently?"), "diary"] as const,
    ] },
    { id: "drama", name: t("短剧","Short drama"), prompts: [
      [t("反转喜剧","Comic reversal"), t("观众会先猜错什么？用一个具体细节改变这个判断。","Use one concrete detail to overturn the audience’s first guess."), "story"] as const,
      [t("无对白短片","Silent short"), t("关掉声音，从哪个动作还能看懂人物的决定？","With the sound off, which action still reveals the decision?"), "silent"] as const,
      [t("系列番外","Side story"), t("只带入本次需要的关系，让初见主角的人也能看懂这件事。","Give newcomers just enough context to understand the relationships."), "story"] as const,
    ] },
    { id: "explain", name: t("讲解","Explain"), prompts: [
      [t("科普实验","Experiment"), t("先让观众预测，明确哪些条件保持不变，再展示可观察的结果。","Ask for a prediction, identify constants, then show an observable result."), "experiment"] as const,
      [t("操作教程","Tutorial"), t("说明从哪里开始，指出操作对象，最后给出成功信号和出错时的办法。","Show the starting point, the action, what success looks like and how to recover."), "tutorial"] as const,
      [t("校园导览","Campus tour"), t("从一个地标出发，沿途给出方向，到达时核对入口标识。","Start at a landmark, give directions and verify the sign at the entrance."), "tour"] as const,
    ] },
    { id: "promo", name: t("宣传","Promotion"), prompts: [
      [t("创意广告","Creative ad"), t("先选一个真实卖点，再想观众在哪一刻能亲眼看见它。","Choose one verified benefit. When can viewers see it for themselves?"), "ad"] as const,
      [t("活动预告","Event"), t("选一个能让人期待的现场细节，核对时间、地点和参加方式。","Preview a memorable moment and check the time, venue and how to join."), "event"] as const,
      [t("品牌故事","Brand story"), t("用一次真实的选择，讲出这个团队重视的东西。","Show what a team values through a decision it actually made."), "brand"] as const,
    ] },
  ];
  const cards = [
    {
      id: "tent", art: new URL("./art/tent.svg", import.meta.url).href,
      topics: ["story","drama","explain","promo"], title: t("帐篷里的怪兽","Monster in the tent"),
      tag: t("一篇原文，三种改编","One text, three adaptations"), hook: t("一只小纸兔，投出一只比帐篷还高的怪兽。","A paper rabbit casts a shadow taller than a tent."),
      source: "夜里，帐篷上冒出一只巨大的长耳怪兽。\nSammy 挪动手电前的纸兔，怪兽忽大忽小。\n原来，纸兔越靠近小灯，幕上的影子越大。",
      versions: [
        { name: t("剧情改编","Drama"), goal: "story" as const satisfies AdaptationGoal, beats: examples[0], cue: t("先看到异常，跟着角色接近真相，揭晓后用反应收尾。","Follow a character toward an unexplained sight. End on their reaction to the discovery.") },
        { name: t("讲解演示","Demonstration"), goal: "experiment" as const satisfies AdaptationGoal, beats: examples[1], cue: t("先看现象，保持其他条件不变，只改变一项，再反向操作验证结果。","Show the effect. Change one variable, then reverse it to test the result.") },
        { name: t("广告揭晓","Product reveal"), goal: "ad" as const satisfies AdaptationGoal, beats: examples[2], cue: t("先让人看见意想不到的效果，放大误会，最后揭晓产生效果的商品。","Show a surprising effect, deepen the misunderstanding, then reveal the product behind it.") },
      ],
    },
    {
      id: "drums", art: new URL("./art/drums.svg", import.meta.url).href,
      topics: ["promo","drama"], title: t("谁在练鼓？","Who’s drumming?"),
      tag: t("泰式反转广告","Twist ad"), hook: t("邻居全都来抗议，屋里却连一件乐器也没有。","The neighbors complain. There’s no instrument in the room."),
      source: "整栋楼都在找半夜练鼓的人。\n鼓点越敲越快，大家循声走到一扇门前。\n门开了。Sammy 举起一只正在响的迷你音箱。",
      versions: [{ name: t("末句揭晓","Last-line reveal"), goal: "ad" as const satisfies AdaptationGoal, beats: examples[3], cue: t("从大家都注意到的动静开始，让不同人的反应把误会推高，用商品的实际表现解开误会。","Start with a shared disturbance, build a misunderstanding through reactions, then resolve it with the product in use.") }],
    },
    {
      id: "shadow", art: new URL("./art/shadow.svg", import.meta.url).href,
      topics: ["explain","life"], title: t("把影子变大","Growing shadows"),
      tag: t("先猜，再试","Predict and test"), hook: t("不换纸兔，不动幕布，怎样把影子放大？","Same rabbit, same screen. How do you enlarge the shadow?"),
      source: "桌上有一盏小灯、一只纸兔和一块白幕。\n固定灯和幕。让纸兔沿光束靠近灯，再靠近白幕。\n白幕上，兔影先变大，再变小。",
      versions: [{ name: t("实验演示","Experiment"), goal: "experiment" as const satisfies AdaptationGoal, beats: examples[1], cue: t("给出可复现的问题，交代观察对象和固定条件，比较操作前后的差异。","Pose a testable question, show the setup and compare before and after.") }],
    },
    {
      id: "beacon", art: new URL("./art/beacon.svg", import.meta.url).href,
      topics: ["story","drama"], title: t("最后一班岗","The last shift"),
      tag: t("留白","Subtext"), hook: t("灯塔熄灭前，她收到一封二十年前的信。","A letter arrives twenty years late, just before the light goes out."),
      source: "江岚在灯塔值最后一班岗。\n小满递来一封信，说它在路上走了二十年。\n江岚没有接信，先把对面的椅子拉开了。",
      versions: [{ name: t("以动作作答","An unspoken answer"), goal: "story" as const satisfies AdaptationGoal, beats: examples[4], cue: t("从习惯动作写起，让一件旧物打断它，留给人物一个代替回答的动作。","Interrupt a routine with an object from the past. Let a gesture answer the question.") }],
    },
    {
      id: "guide", art: new URL("./art/guide.svg", import.meta.url).href,
      topics: ["life","drama","story"], title: t("向导的考题","The guide’s test"),
      tag: t("身份互换","Role reversal"), hook: t("第三次经过钟楼时，向导突然走到了队尾。","On the third pass by the bell tower, the guide drops to the back."),
      source: "新生问路，Sammy 拍着胸口说跟我走。\n第三次经过钟楼，新生忍不住提出带路。\nSammy 把小旗递给他，恭喜他通过向导考核。",
      versions: [{ name: t("重复与变化","Repetition and change"), goal: "story" as const satisfies AdaptationGoal, beats: examples[5], cue: t("先建立人物的自信，用重复出现的细节暴露问题，最后交换双方的位置。","Establish confidence. Let a recurring detail expose the problem, then reverse the roles.") }],
    },
    {
      id: "letter", art: new URL("./art/letter.svg", import.meta.url).href,
      topics: ["promo","life","explain"], title: t("一封迟到的信","A letter to the future"),
      tag: t("活动邀请","Invitation"), hook: t("给未来的自己寄一封信，等毕业再拆。","Mail a letter to yourself and open it at graduation."),
      source: "迎新日，在信纸上写下今天最想记住的事。\n在信封上写下自己的名字，在背面写下毕业年份。\n把信交到迎新台，交换一张同号的取信卡。",
      versions: [{ name: t("参与引导","How to participate"), goal: "event" as const satisfies AdaptationGoal, beats: examples[6], cue: t("从一个和读者有关的问题切入，展示参加过程，交代如何确认参与成功。","Open with a personal question, show how to join and explain how to confirm participation.") }],
    },
  ];
  return { topics, cards };
}
export type InspirationCard = ReturnType<typeof inspirationCatalog>["cards"][number];
