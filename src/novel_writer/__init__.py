"""NovelWriter: Zero-cognitive-load commercial serial novel & AI-Canvas pre-production engine."""

from novel_writer.asset_stylist import compile_styled_assets
from novel_writer.audiobook import (
    compile_audiobook_script,
    list_project_audiobooks,
    render_audiobook,
)
from novel_writer.auditor import evaluate_blind_reader, scan_readability
from novel_writer.drama_compiler import compile_episodes_and_shotlists
from novel_writer.exporter import (
    build_aicanvas_project_archive,
    build_aicassets_archive,
    compile_production_pack,
    export_ai_canvas_bundle,
)
from novel_writer.greenlight import answer_question, diagnose_idea, run_express_flow
from novel_writer.intent_compiler import compile_user_intent, decision_pre_route
from novel_writer.llm import LLMClient
from novel_writer.music_director import compile_music_pack
from novel_writer.rolling import extract_rolling_ledger, run_rolling_batch
from novel_writer.storage import import_prototype_run, init_project_dir, rebuild_manuscripts
from novel_writer.studio import compile_pilot_bible, write_pilot_chapters
from novel_writer.voice_director import compile_voice_cast

__version__ = "0.4.1"

__all__ = [
    "LLMClient",
    "__version__",
    "answer_question",
    "build_aicanvas_project_archive",
    "build_aicassets_archive",
    "compile_audiobook_script",
    "compile_episodes_and_shotlists",
    "compile_music_pack",
    "compile_pilot_bible",
    "compile_production_pack",
    "compile_styled_assets",
    "compile_user_intent",
    "compile_voice_cast",
    "decision_pre_route",
    "diagnose_idea",
    "evaluate_blind_reader",
    "export_ai_canvas_bundle",
    "extract_rolling_ledger",
    "import_prototype_run",
    "init_project_dir",
    "list_project_audiobooks",
    "rebuild_manuscripts",
    "render_audiobook",
    "run_express_flow",
    "run_rolling_batch",
    "scan_readability",
    "write_pilot_chapters",
]
