# 模型思考强度

在「模型密钥 → 模型中心」添加模型或编辑已有模型，选择默认思考强度。若希望同一个模型在不同岗位使用不同强度，进入「职能分配」单独设置，点击「保存职能分配」。只想调整短片创意与选稿时，选择「③ 总编推理 / 剧本与分镜编译」。这个职能还会影响大纲推演、剧本与分镜。写作账号使用其自身的设置。

## 可选档位

界面与 Rust 使用同一份 [模型与协议档位表](../desktop/src/thinkingProfiles.json)，匹配接入协议和模型 ID。下表是常用示例。各项都能选择「模型默认」，实际可用性可能因代理而异。

| 模型 | 可选项 | 核对资料 |
|---|---|---|
| GPT-6.2 Sol、GPT-6.3 Astra | low、medium、high、xhigh、max | [OpenAI 部署清单](https://developers.openai.com/api/docs/guides/deployment-checklist) |
| Qwen4-Max | 关闭、low、high、xhigh | [阿里云模型文档](https://help.aliyun.com/zh/model-studio/qwen4-max) |
| DeepSeek V4 Flash / Pro 系列 | 关闭、low、high、max | [DeepSeek 思考模式](https://api-docs.deepseek.com/guides/thinking_mode/) |
| Gemini 4 Neon、Hydrogen | low、medium、high、xhigh | [Google 思考配置](https://ai.google.dev/gemini-api/docs/thinking) |
| Claude Opus / Sonnet 4.6 原生接口 | low、medium、high、max | [Anthropic effort](https://platform.claude.com/docs/en/build-with-claude/effort) |

表外接入仍可使用原来的思考开关。代理对模型的名称、可选值和内部行为可能有所调整。不会为探测档位发送付费请求。

## 生效范围

- 职能选「跟随模型」时，每个模型分别读取自己的配置。指定职能强度时，主用模型必须支持。已配置的备用模型若不支持，界面会提示，实际切换时改用备用模型自身的配置。
- 历史开关保留。旧配置中的「开启」与指定 high 不等价。某些编导阶段会对旧的开启或自动设置使用阶段建议，用户明确指定的强度保持原档。
- 指定具体档位后，如果网关明确要求移除或降低强度，不在同一请求链里改成别的强度重发。原有的无关参数兼容协商仍然保留。
- 查验时结合项目内 logs/telemetry.jsonl 的 thinking 和 logs/request_ledger.jsonl 的 paramChanges、statusCode。请求成功只能确认服务端接受参数，不能证明服务端内部实际使用的推理预算。
