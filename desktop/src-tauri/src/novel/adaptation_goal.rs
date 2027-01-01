//! Optional screen adaptation choices. User text is always source material, never a system instruction.
use serde::{Deserialize, Serialize};

/// Stable values shared with the desktop. Absence inherits the project, Original explicitly opts out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AdaptationGoal {
    Original,
    /// 仅用于新短作品，按已成稿的表达方式改编。
    Short,
    Story,
    Diary,
    Silent,
    Experiment,
    Tutorial,
    Tour,
    Ad,
    Event,
    Brand,
    Comparison,
}

/// All four passes work toward the same outcome, with stage-specific responsibilities.
pub(crate) struct Treatment {
    pub writer: String,
    pub director: String,
    pub translator: String,
    pub critic: String,
}

/// 供商业策划和比稿共享。只规定创作判断，不规定反转、镜数或表现风格。
pub(crate) const PRODUCT_STORY: &str = "从人此刻具体想做成的小事出发，或从一个能亲眼、亲耳验证的变化出发。构思时试着抽走商品：若戏仍原样成立，换一个让其真实用途改变行动的切口。卖点靠差异成立时，让观众亲历原先的麻烦与使用后的变化，保持同一关键条件。若只靠人更小心或换了做法就能解释结果，请重新设计行动。感受不能升级成绝对性能。比较几种收尾，只写最有余味的一种。幽默可来自误判、反应或商品能解决与不能解决之间的落差，最后的记忆仍能指回商品。也可安静、直接，无需强求笑点或反转。";

/// 创作收笔时从观众角度核对可感知的因果，不强求展示顺序、解释台词或指定笑点。
pub(crate) const PRODUCT_REVIEW: &str = "遮住设定再读正文。哪些声响或动作能让初看的观众明白此刻为什么要做、牵挂着谁？若差异决定卖点，让人当场经历两次可比的体验。沿各人的位置试演到结尾，手能否够到、眼能否看到、物品用掉后还剩多少、再用的从哪来？在正文里解决，别输出检查过程。用户的原意、禁令与无对白等要求优先于技巧建议和策划骨架。";

impl AdaptationGoal {
    /// 只为明确的创意广告补缺省改编目标，尊重用户指定的其他路径。
    pub(crate) fn for_project(goal: Option<Self>, story_type: &str) -> Option<Self> {
        goal.or_else(|| (story_type.trim() == "brand_creative").then_some(Self::Ad))
    }

    /// 没有立项写法的旧项目仍允许空值。新短稿只从入口和显式选项继承，不猜关键词。
    pub(crate) fn for_short(goal: Option<Self>, kind: &str) -> Self {
        Self::for_project(goal, kind).unwrap_or(Self::Short)
    }

    /// 短稿和资料稿均不带入连载章节写作要求。短稿本身可以是纯虚构。
    pub(crate) fn source_led(self) -> bool {
        self == Self::Short || self.information()
    }

    pub(crate) fn information(self) -> bool {
        !matches!(self, Self::Original | Self::Short | Self::Story | Self::Silent | Self::Ad)
    }

    /// Only real-world observations and promises need a comparison with source measurements.
    pub(crate) fn checks_claims(self) -> bool {
        self.information() || self == Self::Ad
    }

    pub(crate) fn treatment(self) -> Option<Treatment> {
        use AdaptationGoal::*;
        let (name, objective, write, direct, check) = match self {
            Original => return None,
            Short => ("自由短稿", "沿用这份短稿自己的表达方式和节奏",
                "先辨认观众的体验来自哪儿。局部、片段和非剧情可以独立成立。无需补人物生平、起因或大结局，原稿有完整情节则保留必要因果。",
                "从观众此刻要看、要听或要等的东西决定视点、停顿与切换。让有用的留白留下，不因画面暂时安静就加戏。",
                "原稿的独特体验、事实边界和有意的省略仍然成立"),
            Story => ("剧情", "让观众跟着人物发现变化",
                "找出决定前后的触发点和人物关系，保留原作的留白；不必强造悬念。",
                "决定观众比人物先看见还是后看见。若声音改变决定，让观众有机会看到变化前的意向和听到后的反应，声音可先于声源入画。",
                "拿掉解释后，转折仍有可见或可听的依据，揭晓时机合理"),
            Diary => ("日常纪实", "保留叙述者的真实视角",
                "按亲历细节组织，区分原话、听说与感受；不补对白、冲突或他人内心。",
                "从能定位时空的生活细节进入，保留现场声；记忆与亲见要可区分。",
                "人物、地点、原话可追溯，没有把推测演成事实"),
            Silent => ("无对白短片", "不用台词或旁白也能读懂",
                "lines 留空。把意图转为动作、物件变化和反应；若与锁定原声冲突，保留锁定并报告。",
                "用前后状态、视线和停顿传递动机，允许环境声。遮住大段文字检查动作是否仍能读懂。",
                "静音时因果仍成立，未新增对白、旁白或口型"),
            Experiment => ("科普实验", "让人看懂现象与证据之间的关系",
                "区分观察、假设和结论。交代固定条件与变化量，原文支持时才演示反向验证。",
                "先让人辨认装置、操作对象和参照物，前后尽量同尺度。区分预先准备和现场操作，换件时让人追踪保留的对象，留出取放路径和看结果的时间。",
                "变化量与固定条件可辨，观察结果和解释均有依据"),
            Tutorial => ("操作教程", "让观众能照着完成操作",
                "保留前置条件、关键步骤、警示与可观察的完成信号；缺失的操作或故障处理不可猜。",
                "先定位操作对象，再展示操作到反馈。保持方向和前后状态，给结果特写或停留。",
                "依赖顺序正确，动作对象、必要警示与反馈可辨"),
            Tour => ("实地导览", "让观众能识别路线和目的地",
                "以真实地标组织位置、方向、转向与抵达依据。未提供的路径、距离或通行条件不补写。",
                "转向前建立参照物，转向后复认朝向，抵达时给入口或地标；跳过路段要让人知道。",
                "路线、方向和入口与原文一致，未用切镜伪造连通"),
            Ad => ("创意广告", "用真实使用结果让人记住产品",
                "从原文挑出当下动机、产品介入与结果。原文有参照的，哪怕是回忆或平时的体验，也用真实对应的声画表现，单靠表情不能证明差异。复核道具的来源、去向与剩余数量，歧义不要擅自坐实。压缩时先试删转折后无关的解释或枝节，保留指定结尾。把笑点、情绪或发现留在最能让人想起产品的动作、声音或原话上。不要另编效果、价格、口碑。",
                "只看具体机位、只听实际声音，观众能把变化归给什么？先核对产品起作用的条件是否在画面中成立。对比时可复用尺度、方位或底噪，让改变的一项突出。不同声源分清位置和先后，关键结果成立后再给反应。按需延迟揭晓，检查反射、素材、声源是否泄底；留出观众看懂的时间，勿在落点后为凑时长加戏。",
                "保留卖点所依赖的参照和变化，声源、动作与反应先后可辨，收尾使人记得产品，露出时机符合要求，缺标识素材时指出缺口，没有夸大功效"),
            Event => ("活动预告", "让观众知道活动内容和如何参加",
                "从可体验的细节切入，保留原文已有的时间、地点、条件和参与方式。缺项不杜撰。",
                "区分现场预览和参加方法，给已提供的信息安排能辨认的画面或获准原声。必要文字需可靠排字，声画受限时注明待补。",
                "活动要素和参加路径可辨；缺项、渠道受限或不可辨之处应指出"),
            Brand => ("品牌故事", "用可核实的选择与行动呈现价值",
                "让事实和行动支撑价值，尊重品牌和授权边界；不制造用户证言或评价。",
                "先建立人或物的处境，再让观众看见选择及影响。标识按约定露出，勿拟人化为角色。",
                "事实、品牌标识和承诺一致，未添加宣传口号或虚构背书"),
            Comparison => ("对比评测", "让人看清同一维度下的差异",
                "对齐比较对象、条件、单位与证据，区分事实和主观体验。只给相对差值时不补绝对量。",
                "为比较对象建立稳定的身份与参照，用匹配的动作、机位或留时比较前后，标清条件变化。",
                "比较维度、单位、限制与原文相符，没有臆造胜负"),
        };
        let scope = if self == Silent {
            "表演节奏由动作和反应决定。"
        } else {
            "不限定段数、反转或对白。"
        };
        let sound = if self == Silent {
            ""
        } else {
            "说话时也可看听者或操作，声桥保留原声，口部可辨才同步口型。"
        };
        let common = format!("\n【改编目标·{name}】{objective}。原文、授权、声画锁优先；只用已知事实，不把示例当素材。");
        let facts = if self.checks_claims() {
            "布景估计仅供调度。保留原文的条件与不确定性，不把一次观察扩成精确量值、绝对效果或普遍保证。"
        } else {
            ""
        };
        Some(Treatment {
            writer: format!("{common}\n编剧：{write}区分观众必须理解的依据和可省略的重复说明。{scope}"),
            director: format!("{common}\n导演：{direct}{facts}让关键变化可见、可读，按需切换视点。{sound}"),
            translator: format!("{common}\n转写：按导演已定声画保留关键对象、条件、顺序与结果，确保{check}。{facts}不输出本段说明。"),
            critic: format!("{common}\n终审：仅凭成片声画核对{check}。{facts}先核对最能改变观众理解的那处证据。按实际取景和声源检查改变前后是否能读到，勿为口型改变构图。核实关键条件与操作顺序，导演补充的调度不作事实依据。非剧情不以人物冲突、悬念或反转打分；不要新增情节。无法在权限内修正的问题按原协议报告。"),
        })
    }
}

#[cfg(test)]
mod product_tests {
    use super::AdaptationGoal::*;
    use super::*;
    #[test]
    fn only_unset_product_story_inherits_ad() {
        assert_eq!(
            AdaptationGoal::for_project(None, "brand_creative"),
            Some(Ad)
        );
        for goal in [Original, Silent, Brand, Story, Tutorial] {
            assert_eq!(
                AdaptationGoal::for_project(Some(goal), "brand_creative"),
                Some(goal)
            );
        }
        for kind in ["unit_story", "merch_soul", "holiday_promo", "copy_only", ""] {
            assert_eq!(AdaptationGoal::for_project(None, kind), None);
        }
        assert_eq!(AdaptationGoal::for_short(None, "unit_story"), Short);
        assert_eq!(AdaptationGoal::for_short(None, "brand_creative"), Ad);
        for g in [Original, Short, Event, Story, Brand, Tutorial] {
            assert_eq!(AdaptationGoal::for_short(Some(g), "brand_creative"), g);
        }
        assert!(Short.source_led() && !Short.checks_claims());
        let ad = Ad.treatment().unwrap();
        assert!(ad.director.contains("起作用的条件"));
        assert!(ad.translator.contains("参照和变化"));
        assert!(ad.critic.contains("声源"));
        assert!(!Tutorial.treatment().unwrap().writer.contains("卖点"));
    }
}
