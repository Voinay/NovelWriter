"""Exercise the CLI decision chain with a failed Google primary, offline."""

import httpx
import pytest

from novel_writer import llm


@pytest.mark.parametrize("model", ["decision-model", "decision-model-preview"])
def test_bare_decision_model_fallback(monkeypatch, model):
    monkeypatch.setattr(llm, "_resolve_unified_creds", lambda: ("", ""))
    monkeypatch.setattr(llm, "_resolve_provider_creds", lambda p: (f"https://{p}.invalid", p))
    calls = []

    def post(self, url, *, json, headers):
        calls.append(url)
        req = httpx.Request("POST", url)
        if len(calls) == 1:
            assert json["input"] == "brief"
            return httpx.Response(503, request=req)
        assert headers["Authorization"] == "Bearer qwen"
        assert json["model"] == model and json["state"] == "brief"
        return httpx.Response(200, request=req, json={"answers": {"keep": {"noul": 0.8}}})

    monkeypatch.setattr(httpx.Client, "post", post)
    client = llm.LLMClient(slot_overrides={"decision": f"gemini-decision-2,{model}"})
    result = client.decide("test", "brief", {"keep": {"type": "noul"}})
    assert calls == ["https://google.invalid/decisions", "https://qwen.invalid/systemone"]
    assert result["provider"] == "qwen"
    assert result["answers"]["keep"]["noul"] == 0.8
    assert llm._infer_provider("custom-decision-model") == "llm"
