"""
llm.py
生产级多厂商 OpenAI 兼容 + 零输出 Token 概率决策（Google Decisions / Qwen SystemOne）统一路由层。
自动兼容根目录 `.env` 与 `prototype/.env`。
"""

from __future__ import annotations

import json
import os
import re
import time
from dataclasses import dataclass
from pathlib import Path
from typing import Any

import httpx
from dotenv import load_dotenv
from json_repair import repair_json

from novel_writer.exceptions import LLMExecutionError
from novel_writer.storage import ROOT_DIR


def _autoload_env() -> None:
    for candidate in (ROOT_DIR / ".env", ROOT_DIR / "prototype" / ".env"):
        if candidate.exists():
            load_dotenv(candidate, override=False)


_autoload_env()


@dataclass
class EndpointSpec:
    provider: str
    model: str
    base_url: str
    api_key: str
    temperature: float
    timeout_sec: float
    extra_body: dict[str, Any]


def _resolve_unified_creds() -> tuple[str, str]:
    base_url = os.getenv("LLM_BASE_URL", "").strip() or os.getenv("LLM_BASEURL", "").strip()
    api_key = os.getenv("LLM_API_KEY", "").strip()
    return base_url.rstrip("/"), api_key


def _resolve_provider_creds(provider: str) -> tuple[str, str]:
    p = provider.upper()
    if p in ("DEFAULT", "CUSTOM", "OPENAI_COMPAT", "LLM"):
        return _resolve_unified_creds()
    base_url = os.getenv(f"{p}_BASEURL", "").strip() or os.getenv(f"{p}_BASE_URL", "").strip()
    api_key = os.getenv(f"{p}_API_KEY", "").strip()
    return base_url.rstrip("/"), api_key


def _infer_provider(model: str) -> str:
    m = model.lower()
    if "gemini" in m:
        return "google"
    if m.startswith(("gpt-", "o1", "o3", "o4")):
        return "openai"
    if "deepseek" in m:
        return "deepseek"
    if "qwen" in m or m in ("decision-model", "decision-model-preview"):
        return "qwen"
    return "llm"


def resolve_slot_chain(slot: str, override_spec: str | None = None) -> list[EndpointSpec]:
    slot_u = slot.upper()
    default_temps = {"REASONING": 0.7, "PROSE": 0.85, "FAST": 0.4, "DECISION": 0.0}
    temp_s = os.getenv(f"SLOT_{slot_u}_TEMPERATURE", "").strip()
    temperature = float(temp_s) if temp_s else default_temps.get(slot_u, 0.7)
    to_s = os.getenv(f"SLOT_{slot_u}_TIMEOUT_SEC", "").strip()
    timeout_sec = float(to_s) if to_s else (45.0 if slot_u == "DECISION" else 180.0)

    extra_body: dict[str, Any] = {}
    extra_raw = os.getenv(f"SLOT_{slot_u}_EXTRA_BODY_JSON", "").strip()
    if extra_raw:
        try:
            parsed = json.loads(extra_raw)
            if isinstance(parsed, dict):
                extra_body = parsed
        except json.JSONDecodeError:
            pass

    defaults = {
        "REASONING": "gpt-4.1",
        "PROSE": "gpt-4.1",
        "FAST": "gpt-4.1-mini",
        "DECISION": "",
    }
    raw_spec = (
        (override_spec or "").strip()
        or os.getenv(f"SLOT_{slot_u}", "").strip()
        or os.getenv(f"SLOT_{slot_u}_MODEL", "").strip()
        or defaults.get(slot_u, "gpt-4.1")
    )

    uni_url, uni_key = _resolve_unified_creds()
    chain: list[EndpointSpec] = []
    for item in [x.strip() for x in raw_spec.split(",") if x.strip()]:
        has_prefix = ":" in item
        if has_prefix:
            prov, model = [p.strip() for p in item.split(":", 1)]
            prov = prov.lower()
            base_url, api_key = _resolve_provider_creds(prov)
        else:
            model = item
            prov = _infer_provider(model)
            # Prefer unified OpenAI-compatible connection for plain model IDs; fallback to vendor env vars
            if uni_url and uni_key:
                base_url, api_key = uni_url, uni_key
            else:
                base_url, api_key = _resolve_provider_creds(prov)
        if not base_url:
            base_url = os.getenv(f"SLOT_{slot_u}_BASE_URL", "").strip().rstrip("/") or uni_url
        if not api_key:
            api_key = os.getenv(f"SLOT_{slot_u}_API_KEY", "").strip() or uni_key
        if base_url and api_key and model:
            chain.append(EndpointSpec(prov, model, base_url, api_key, temperature, timeout_sec, dict(extra_body)))

    if not chain:
        raise LLMExecutionError(
            f"槽位 [{slot}] 未解析到可用凭据（spec={raw_spec}），请在 .env 或桌面端设置中配置 LLM_BASE_URL / LLM_API_KEY。",
            {"slot": slot, "spec": raw_spec},
        )
    return chain


def strip_thinking(text: str) -> str:
    return re.sub(r"<think>.*?</think>", "", text, flags=re.DOTALL).strip()


def _unwrap_relay_payload(obj: Any) -> Any:
    if isinstance(obj, list) and obj and all(isinstance(x, str) for x in obj):
        joined = "".join(obj).strip()
        if not joined:
            raise ValueError("Empty string array response")
        try:
            return extract_json_payload(joined)
        except Exception:
            if len(obj) > 1:
                return extract_json_payload('","'.join(obj))
            raise
    if isinstance(obj, list) and obj and all(isinstance(x, dict) for x in obj):
        if all(("op" in x and "path" in x) or set(x.keys()) == {"from", "to"} for x in obj):
            raise ValueError("Model returned diff patch array instead of full JSON object")
        if any(any(k in x for k in ("thought", "thinking", "reasoning", "final_answer")) for x in obj):
            for item in reversed(obj):
                for key in ("final_answer", "answer", "output", "result", "response"):
                    val = item.get(key)
                    if val:
                        return extract_json_payload(val) if isinstance(val, str) else _unwrap_relay_payload(val)
            if all(set(x.keys()) <= {"thought", "thinking", "reasoning"} for x in obj):
                raise ValueError("Model returned thought-only wrapper without final_answer")
        if len(obj) == 1:
            return _unwrap_relay_payload(obj[0])
    if isinstance(obj, dict):
        if "thought" in obj or "thinking" in obj:
            for key in ("final_answer", "answer"):
                val = obj.get(key)
                if val:
                    return extract_json_payload(val) if isinstance(val, str) else _unwrap_relay_payload(val)
        if obj and set(obj.keys()) <= {"thought", "thinking", "reasoning"}:
            raise ValueError("Model returned thought-only dict without final_answer")
    return obj


def extract_json_payload(raw_text: str) -> Any:
    text = strip_thinking(raw_text)
    if not text:
        raise ValueError("Empty response")
    if text.startswith(("{", "[")):
        try:
            return _unwrap_relay_payload(json.loads(text))
        except json.JSONDecodeError:
            pass
    fence = re.search(r"```(?:json)?\s*([\s\S]*?)```", text, flags=re.IGNORECASE)
    candidate = fence.group(1).strip() if fence else text
    try:
        parsed = json.loads(candidate)
    except json.JSONDecodeError:
        parsed = json.loads(repair_json(candidate))
    return _unwrap_relay_payload(parsed)


class LLMClient:
    """多槽位 LLM 与零输出 Token Decision 路由器。"""

    def __init__(
        self,
        log_dir: Path | None = None,
        slot_overrides: dict[str, str] | None = None,
        quiet: bool = False,
    ):
        self.log_dir = log_dir
        self.slot_overrides = {k.lower(): v for k, v in (slot_overrides or {}).items() if v}
        self.quiet = quiet
        if self.log_dir:
            self.log_dir.mkdir(parents=True, exist_ok=True)
        self.call_count = 0

    def clone_with_overrides(self, overrides: dict[str, str]) -> "LLMClient":
        merged = dict(self.slot_overrides)
        merged.update({k.lower(): v for k, v in overrides.items() if v})
        return LLMClient(log_dir=self.log_dir, slot_overrides=merged, quiet=self.quiet)

    def _log_telemetry(self, record: dict[str, Any], prompt_dump: dict[str, Any] | None = None) -> None:
        if not self.log_dir:
            return
        with (self.log_dir / "telemetry.jsonl").open("a", encoding="utf-8") as f:
            f.write(json.dumps(record, ensure_ascii=False) + "\n")
        if prompt_dump is not None:
            safe_step = re.sub(r"[^a-zA-Z0-9_-]+", "_", str(record.get("step", "call")))[:50]
            dump_path = self.log_dir / f"call_{record['call_id']:03d}_{safe_step}.json"
            dump_path.write_text(json.dumps(prompt_dump, ensure_ascii=False, indent=2), encoding="utf-8")

    def _chat_one(
        self,
        spec: EndpointSpec,
        slot: str,
        step: str,
        system_prompt: str,
        user_prompt: str,
        expect_json: bool,
        temperature: float | None,
        max_tokens: int | None,
    ) -> str:
        url = f"{spec.base_url}/chat/completions"
        headers = {"Authorization": f"Bearer {spec.api_key}", "Content-Type": "application/json"}
        payload: dict[str, Any] = {
            "model": spec.model,
            "messages": [
                {"role": "system", "content": system_prompt},
                {"role": "user", "content": user_prompt},
            ],
            "temperature": spec.temperature if temperature is None else temperature,
        }
        if max_tokens is not None:
            payload["max_completion_tokens" if spec.provider == "openai" else "max_tokens"] = max_tokens
        if expect_json and spec.provider != "qwen":
            payload["response_format"] = {"type": "json_object"}
        extra = dict(spec.extra_body)
        if slot.lower() in ("prose", "fast", "reasoning") and spec.provider == "qwen" and "enable_thinking" not in extra:
            extra["enable_thinking"] = False
        if extra:
            payload.update(extra)

        last_err: Exception | None = None
        for attempt in range(1, 4):
            t0 = time.time()
            try:
                with httpx.Client(timeout=spec.timeout_sec) as client:
                    resp = client.post(url, headers=headers, json=payload)

                if resp.status_code == 400:
                    err_txt = resp.text
                    changed = False
                    if "response_format" in payload and ("response_format" in err_txt or "json_object" in err_txt):
                        payload.pop("response_format", None)
                        changed = True
                    if "temperature" in payload and "temperature" in err_txt:
                        payload.pop("temperature", None)
                        changed = True
                    if "enable_thinking" in payload and "enable_thinking" in err_txt:
                        payload.pop("enable_thinking", None)
                        changed = True
                    if "max_tokens" in payload and "max_completion_tokens" in err_txt:
                        payload["max_completion_tokens"] = payload.pop("max_tokens")
                        changed = True
                    if changed:
                        continue

                if resp.status_code in (429, 500, 502, 503, 504):
                    wait = min(8, 2**attempt)
                    time.sleep(wait)
                    last_err = RuntimeError(f"HTTP {resp.status_code}: {resp.text[:160]}")
                    continue

                resp.raise_for_status()
                data = resp.json()
                elapsed = round(time.time() - t0, 2)
                raw_content = data["choices"][0]["message"].get("content") or ""
                usage = data.get("usage") or {}
                prompt_details = usage.get("prompt_tokens_details") or {}
                record = {
                    "call_id": self.call_count,
                    "step": step,
                    "slot": slot,
                    "provider": spec.provider,
                    "model": spec.model,
                    "elapsed_sec": elapsed,
                    "prompt_tokens": usage.get("prompt_tokens", 0),
                    "completion_tokens": usage.get("completion_tokens", 0),
                    "cached_tokens": prompt_details.get("cached_tokens", 0),
                }
                self._log_telemetry(
                    record,
                    prompt_dump={
                        "meta": record,
                        "system_prompt": system_prompt,
                        "user_prompt": user_prompt,
                        "response": raw_content,
                    },
                )
                return strip_thinking(raw_content)
            except Exception as exc:  # noqa: BLE001
                last_err = exc
                time.sleep(min(6, 2**attempt))
        raise LLMExecutionError(f"{spec.provider}:{spec.model} 调用失败: {last_err}", {"step": step, "model": spec.model})

    def _chat(
        self,
        slot: str,
        step: str,
        system_prompt: str,
        user_prompt: str,
        expect_json: bool = False,
        temperature: float | None = None,
        max_tokens: int | None = None,
    ) -> str:
        self.call_count += 1
        chain = resolve_slot_chain(slot, self.slot_overrides.get(slot.lower()))
        errors: list[str] = []
        for spec in chain:
            try:
                return self._chat_one(spec, slot, step, system_prompt, user_prompt, expect_json, temperature, max_tokens)
            except Exception as exc:  # noqa: BLE001
                errors.append(str(exc))
        raise LLMExecutionError(f"槽位 [{slot}] 候选链全部失败 ({step}): {' | '.join(errors)}", {"slot": slot, "step": step})

    def call_text(
        self,
        slot: str,
        step: str,
        system_prompt: str,
        user_prompt: str,
        temperature: float | None = None,
        max_tokens: int | None = None,
    ) -> str:
        return self._chat(slot, step, system_prompt, user_prompt, False, temperature, max_tokens)

    def call_json(
        self,
        slot: str,
        step: str,
        system_prompt: str,
        user_prompt: str,
        temperature: float | None = None,
        max_tokens: int | None = None,
    ) -> Any:
        raw = self._chat(slot, step, system_prompt, user_prompt, True, temperature, max_tokens)
        try:
            return extract_json_payload(raw)
        except Exception as exc:  # noqa: BLE001
            raise LLMExecutionError(f"JSON 解析失败 ({step}): {exc}", {"step": step, "preview": raw[:300]}) from exc

    def decide(
        self,
        step: str,
        context_text: str,
        questions: dict[str, dict[str, Any]],
    ) -> dict[str, Any]:
        """调用零输出 Token 概率决策 API（Google `/decisions` 或 Qwen `/systemone`）。"""
        self.call_count += 1
        chain = resolve_slot_chain("decision", self.slot_overrides.get("decision"))
        errors: list[str] = []
        for spec in chain:
            if spec.provider == "openai":
                continue
            try:
                t0 = time.time()
                if spec.provider == "google":
                    google_root = re.sub(r"/openai/?$", "", spec.base_url)
                    url = f"{google_root}/decisions"
                    headers = {"x-goog-api-key": spec.api_key, "Content-Type": "application/json"}
                    payload = {"model": spec.model, "input": context_text, "questions": questions}
                elif spec.provider == "qwen":
                    url = f"{spec.base_url}/systemone"
                    headers = {"Authorization": f"Bearer {spec.api_key}", "Content-Type": "application/json"}
                    payload = {"model": spec.model, "state": context_text, "questions": questions}
                else:
                    raise ValueError(f"不支持的 Decision 厂商: {spec.provider}")

                with httpx.Client(timeout=spec.timeout_sec) as client:
                    resp = client.post(url, headers=headers, json=payload)
                resp.raise_for_status()
                data = resp.json()
                elapsed = round(time.time() - t0, 3)
                usage = data.get("usage") or {}
                in_tokens = usage.get("total_input_tokens") or usage.get("input_tokens") or 0
                record = {
                    "call_id": self.call_count,
                    "step": step,
                    "slot": "decision",
                    "provider": spec.provider,
                    "model": spec.model,
                    "elapsed_sec": elapsed,
                    "prompt_tokens": in_tokens,
                    "completion_tokens": 0,
                }
                self._log_telemetry(
                    record,
                    prompt_dump={"meta": record, "context_preview": context_text[:1200], "questions": questions, "response": data},
                )
                return {"provider": spec.provider, "model": spec.model, "answers": data.get("answers", {}), "usage": usage}
            except Exception as exc:  # noqa: BLE001
                errors.append(f"{spec.provider}:{spec.model} -> {exc}")
        raise LLMExecutionError(f"Decision 模型全部失败 ({step}): {' | '.join(errors)}", {"step": step})
