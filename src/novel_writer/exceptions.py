"""Structured exceptions for NovelWriter."""

from __future__ import annotations

from typing import Any


class NovelWriterError(Exception):
    """Base error carrying a machine-readable error code and optional details."""

    def __init__(self, code: str, message: str, details: dict[str, Any] | None = None):
        super().__init__(message)
        self.code = code
        self.message = message
        self.details = details or {}

    def to_dict(self) -> dict[str, Any]:
        return {
            "ok": False,
            "error": {
                "code": self.code,
                "message": self.message,
                "details": self.details,
            },
        }


class InputValidationError(NovelWriterError):
    def __init__(self, message: str, details: dict[str, Any] | None = None):
        super().__init__("INVALID_INPUT", message, details)


class ProjectNotFoundError(NovelWriterError):
    def __init__(self, slug: str, path: str):
        super().__init__("PROJECT_NOT_FOUND", f"未找到小说项目 '{slug}'（路径：{path}）", {"project": slug, "path": path})


class LLMExecutionError(NovelWriterError):
    def __init__(self, message: str, details: dict[str, Any] | None = None):
        super().__init__("LLM_EXECUTION_ERROR", message, details)
