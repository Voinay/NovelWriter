//! 新短篇的独立构思、匿名选稿与有界试读。未通过的稿件只留在 state，不写入章节或批准记录。
mod ballot;
mod craft;
#[cfg(test)]
mod craft_tests;
mod methods;
mod prompts;
mod response;
mod snapshot;

use super::llm::DraftRoute;
use super::{adaptation_goal::AdaptationGoal, llm::LLMClient, storage::atomic_write_json};
use crate::response::{AppError, AppResult};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::Path;

pub(crate) use ballot::choose;
pub(crate) use methods::menu;
pub(crate) use response::{ballot_envelope, public_notes, read_ballot};
pub(crate) use snapshot::selected_snapshot;

/// 只由短篇入口显式指定。缺省的已有请求走旧分支，不改变旧草稿的指纹。
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CreativeMode {
    Quick,
    Standard,
    Deep,
}

/// 所有创作步骤共用不可变的制片要求。审阅不带作者标记、推荐或选稿评语。
pub(crate) struct Commission<'a> {
    pub mode: CreativeMode,
    pub kind: &'a str,
    pub goal: Option<AdaptationGoal>,
    pub no_dialogue: bool,
    pub lang: &'a str,
    pub pacing: &'a str,
    pub target: Option<u32>,
    pub context: &'a str,
    pub skills: &'a [String],
}

#[derive(Serialize)]
struct Idea {
    factual: bool,
    declared_fiction: bool,
    tools: Vec<String>,
    lens: String,
    core: String,
}
impl Idea {
    fn parse(raw: &str) -> AppResult<Self> {
        let txt = raw.trim();
        if let Some(idea) = craft::selection(txt) {
            return idea;
        }
        let (lens, core) = match txt.split_once('\n') {
            Some((tag, body)) => match tag.trim().strip_prefix('@') {
                Some(id) => {
                    let lead = id
                        .split(['·', '/', '：', ':', '｜', '|'])
                        .next()
                        .unwrap_or_default()
                        .trim();
                    if methods::lens(lead, false).is_empty() {
                        ("", txt)
                    } else if id.trim() == lead {
                        (lead, body.trim())
                    } else {
                        // 带副题的标签也能引用卡片，但保留作者对手法的全部限定。
                        (lead, txt)
                    }
                }
                None => ("", txt),
            },
            None => ("", txt),
        };
        if core.is_empty() {
            return Err(AppError::llm("未收到有效构思"));
        }
        Ok(Self {
            declared_fiction: false,
            factual: matches!(lens, "纪实" | "说明"),
            tools: vec![],
            lens: lens.into(),
            core: core.into(),
        })
    }
}
#[derive(Serialize)]
struct Manuscript {
    title: String,
    text: String,
}
impl Manuscript {
    fn parse(raw: &str) -> AppResult<Self> {
        let raw = raw.trim();
        let (title, text) = if let Some(h) = raw.strip_prefix("# ") {
            h.split_once('\n')
                .map(|(title, body)| (title.trim(), body.trim()))
                .unwrap_or((h, ""))
        } else {
            ("", raw)
        };
        if text.is_empty() {
            return Err(AppError::llm("没有可交付的正文"));
        }
        Ok(Self {
            title: title.to_owned(),
            text: text.to_owned(),
        })
    }
}

impl Commission<'_> {
    async fn pitch(&self, client: &LLMClient, alt: bool, notes: &str) -> AppResult<Idea> {
        let (slot, step) = if alt {
            ("reasoning", "story_idea_other")
        } else {
            ("fast", "story_idea_first")
        };
        let raw = client
            .call_text(
                slot,
                step,
                &self.ideate(alt, notes),
                self.context,
                Some(16384),
            )
            .await?;
        let mut idea = Idea::parse(&response::prose(raw)?)?;
        craft::respect_medium(self.goal, &mut idea);
        if self.no_dialogue && matches!(idea.lens.as_str(), "喜剧" | "潜台词") {
            idea.lens.clear();
        }
        Ok(idea)
    }

    fn author_input(&self, idea: &Idea) -> String {
        json!({"制片要求与素材":self.context,"可取舍的创作设计":idea.core}).to_string()
    }

    // 双稿仍共用作者、制片要求和技法来源。混合入口须两份策划都明确判作虚构。
    fn open_route(&self, first: &Value, take: &Idea) -> bool {
        use AdaptationGoal::*;
        self.mode == CreativeMode::Deep && first["factual"] == false && !take.factual
            && match self.goal {
                Some(Story | Silent | Ad) => true,
                Some(Short) => first["declared_fiction"] == true && take.declared_fiction,
                _ => false,
            }
    }

    async fn alternative(
        &self,
        client: &LLMClient,
        route: &DraftRoute,
        manual: (&str, &[String]),
        path: &Path,
        record: &mut Value,
    ) -> AppResult<Manuscript> {
        // 第二份策划可只负责选技法，审稿人仍只见委托和匿名成稿。
        let (outline, ids) = methods::selected(&client.workspace_root, self.skills, true);
        let take = self.pitch(client, true, &outline).await?;
        record["alternative_idea_skills"] = json!(ids);
        let (writing_notes, used) = craft::notes(self.tool_goal(), &take, manual.0, manual.1);
        record["alternative_craft"] = used;
        let open = self.open_route(&record["idea"], &take);
        let (mut writing, input) = self.second_prompt(&take, &writing_notes, open);
        record["alternative_route"] = json!(if open { "independent" } else { "planned" });
        if !open && record["idea"]["core"] == take.core {
            writing.push_str("\n这个切口已有相同构想。可以放弃构思，从不同着眼点或表达形式独立完成，忠于原委托。");
            record["same_premise"] = json!(true);
        }
        record["alternative_idea"] = json!(take);
        record["alternative_skill"] = craft::legacy_card(&take, manual.0);
        atomic_write_json(path, record)?;
        let txt = client
            .same_author_text(
                route,
                "story_alternative",
                &writing,
                &input,
                32768,
            )
            .await?;
        Manuscript::parse(&response::prose(txt)?)
    }

    async fn reader(
        &self,
        client: &LLMClient,
        brief: &str,
        first: &Manuscript,
    ) -> AppResult<(ballot::Review, String)> {
        let cold = json!({"委托":brief,"正文":first.text});
        ballot::decide(
            client,
            "story_cold_read",
            &prompts::read(),
            &cold,
            "从 accept、revise、rethink 中选一个",
            ballot::review,
        )
        .await
    }

    /// 快速稿直接交付。试读只在需要时追加一次修订或换路。双稿直接比正文，不预测梗概潜力。
    pub(crate) async fn write(
        &self,
        client: &LLMClient,
        path: &Path,
    ) -> AppResult<(Value, String)> {
        use ballot::Review;
        let (plan_notes, plan_ids) = methods::selected(&client.workspace_root, self.skills, true);
        let (notes, author_ids) = methods::selected(&client.workspace_root, self.skills, false);
        let brief = format!("{}\n{}", self.purpose(), self.context);
        let take = self.pitch(client, false, &plan_notes).await?;
        let mut rec = json!({"schema":2,"mode":self.mode,"idea_skills":plan_ids,"author_skills":author_ids,
            "idea":take,"status":"draft"});
        rec["first_skill"] = craft::legacy_card(&take, &notes);
        let (writing_notes, used) = craft::notes(self.tool_goal(), &take, &notes, &author_ids);
        rec["first_craft"] = used;
        atomic_write_json(path, &rec)?;
        let sys = self.author(&take, &writing_notes);
        let (raw, route) = client
            .text_draft(
                "prose",
                "story_author",
                &sys,
                &self.author_input(&take),
                Some(32768),
            )
            .await?;
        let mut best = Manuscript::parse(&response::prose(raw)?)?;
        rec["first"] = json!(best);
        atomic_write_json(path, &rec)?;
        let mut selected = "first";
        let next = match self.mode {
            CreativeMode::Quick => None,
            CreativeMode::Deep => Some((
                "alternative",
                self.alternative(client, &route, (&notes, &author_ids), path, &mut rec)
                    .await?,
            )),
            CreativeMode::Standard => {
                let (action, why) = self.reader(client, &brief, &best).await?;
                rec["review"] = json!({"action":action,"reason":why});
                atomic_write_json(path, &rec)?;
                match action {
                    Review::Accept => None,
                    Review::Revise => {
                        let input =
                            json!({"制片要求与素材":self.context,"初稿":best,"独立试读意见":why});
                        let revise=format!("{sys}\n这是唯一一次修订。保住最好的地方，自行解决试读发现的具体问题，不对读者解释修改过程。");
                        let raw = client
                            .same_author_text(
                                &route,
                                "story_revision",
                                &revise,
                                &input.to_string(),
                                32768,
                            )
                            .await?;
                        Some(("revision", Manuscript::parse(&response::prose(raw)?)?))
                    }
                    Review::Rethink => Some((
                        "alternative",
                        self.alternative(client, &route, (&notes, &author_ids), path, &mut rec)
                            .await?,
                    )),
                }
            }
        };
        if let Some((key, second)) = next {
            rec[key] = json!(second);
            atomic_write_json(path, &rec)?;
            let vote = if best.text == second.text {
                let (result, reason) = self.reader(client, &brief, &best).await?;
                rec["identical_text"] = json!(true);
                ballot::Decision {
                    pick: (result == Review::Accept).then_some(0),
                    reason,
                    tied: result == Review::Accept,
                    excluded: vec![],
                }
            } else {
                choose(
                    client,
                    "story_compare",
                    &brief,
                    &[&best.text, &second.text],
                    true,
                )
                .await?
            };
            rec["comparison"] = json!(vote);
            match vote.pick {
                Some(1) => {
                    selected = key;
                    best = second
                }
                Some(0) => {}
                _ => {
                    rec["status"] = json!("needs_work");
                    atomic_write_json(path, &rec)?;
                    return Err(AppError::llm(format!(
                        "两稿均未通过，已保留工作稿。{}",
                        vote.reason
                    )));
                }
            }
        }
        rec["status"] = json!("selected");
        rec["selected"] = json!(selected);
        atomic_write_json(path, &rec)?;
        let title = if best.title.is_empty() {
            "第1集"
        } else {
            &best.title
        };
        Ok((
            json!({"chapter_title":title,"series_title":best.title,"logline":""}),
            best.text,
        ))
    }
}

#[test]
fn recognize_card_but_keep_the_authors_own_qualifier() {
    let txt = "@喜剧 · 荒诞规则\n主角努力维持体面。";
    let mixed = Idea::parse(txt).unwrap();
    assert_eq!(mixed.lens, "喜剧");
    assert_eq!(mixed.core, txt);
    let custom = "@喜剧之外\n自定义。";
    let own = Idea::parse(custom).unwrap();
    assert_eq!(own.lens, "");
    assert_eq!(own.core, custom);
    assert_eq!(Idea::parse("@喜剧\n正文").unwrap().core, "正文");
}
