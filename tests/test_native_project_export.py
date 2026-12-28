"""End-to-end CLI coverage with isolated synthetic text and a real offline Rust publisher."""

import hashlib
import json
import sqlite3
import tarfile
from pathlib import Path

import pytest

from novel_writer import cli
from novel_writer.exceptions import InputValidationError
from novel_writer.exporter import export_ai_canvas_bundle
from novel_writer.storage import atomic_write_json, atomic_write_text, init_project_dir


def test_native_snapshot_isolated(tmp_path: Path, monkeypatch, capsys) -> None:
    permitted = tmp_path / "输出"
    permitted.mkdir()
    monkeypatch.setattr(cli, "ROOT_DIR", permitted)
    project = init_project_dir("cli_project", projects_root=tmp_path / "inputs")
    atomic_write_json(project / "story_bible.json", {"series_title": "单独直开"})
    atomic_write_text(project / "chapters/ch_001.md", "窗帘轻晃，女孩朝门外看。")
    baseline = {p: p.read_bytes() for p in project.rglob("*") if p.is_file()}
    target = permitted / "副本"
    args = ["export", project.name, "--projects-dir", str(project.parent),
            "--native-project", "--out", str(target), "--json"]
    assert cli.main(args) == 0
    result = json.loads(capsys.readouterr().out)
    assert result["aicanvas_format_version"] == 4
    root = Path(result["native_project_path"])
    assert root.is_relative_to(target) and root.name == "project.aicproj"
    assert Path(result["manifest_path"]).is_file()
    assert all(Path(p).is_file() for p in result["manuscripts_rebuilt"].values())
    assert {p: p.read_bytes() for p in project.rglob("*") if p.is_file()} == baseline
    db = root.parent / ".aicanvas/project.db"
    manifest = json.loads(root.read_text(encoding="utf8"))
    assert manifest["db"] == ".aicanvas/project.db"
    with sqlite3.connect(db.as_uri() + "?mode=ro&immutable=1", uri=True) as conn:
        assert conn.execute("pragma quick_check").fetchone() == ("ok",)
        assert conn.execute("select id from project_root").fetchone() == (manifest["projectId"],)
        assert conn.execute("select count(*) from canvas_nodes").fetchone()[0] > 0
    before = hashlib.sha256(db.read_bytes()).digest()
    assert cli.main(args) != 0
    assert json.loads(capsys.readouterr().out)["error"]["code"] == "INVALID_INPUT"
    with pytest.raises(InputValidationError):
        export_ai_canvas_bundle(project, out_dir=root.parent / "new-package", native_project=True)
    assert hashlib.sha256(db.read_bytes()).digest() == before


def test_shared_v4_publisher_preserves_lineage(tmp_path: Path) -> None:
    project = init_project_dir("cli_revision", projects_root=tmp_path)
    atomic_write_text(project / "chapters/ch_001.md", "新项目第一章。")

    def publish() -> dict:
        result = export_ai_canvas_bundle(project)
        assert result["native_project_path"] is None
        with tarfile.open(result["aicanvas_archive"]) as archive:
            assert json.load(archive.extractfile("manifest.json"))["formatVersion"] == 4
            return json.load(archive.extractfile("exchange.json"))

    first = publish()
    doc = project / "drama/drama_pack.json"
    pack = json.loads(doc.read_text(encoding="utf8"))
    pack["episodes"][0]["episode_script"] = "重新修改的剧本。"
    atomic_write_json(doc, pack)
    second = publish()
    assert first["lineageId"] == second["lineageId"]
    assert first["head"] != second["head"]
    assert first["head"]["revisionId"] in {r["revisionId"] for r in second["revisions"]}


def test_export_preserves_script_without_music_and_pending_without_script(tmp_path: Path) -> None:
    project = init_project_dir("partial", projects_root=tmp_path)
    path = project / "drama/drama_pack.json"
    saved = {"episodes": [{"episode_num": 1, "episode_script": "保留台词", "video_15s_blocks": []}]}
    atomic_write_json(path, saved)
    original = path.read_bytes()
    result = export_ai_canvas_bundle(project)
    assert path.read_bytes() == original
    assert not (project / "drama/music_pack.json").exists()
    with tarfile.open(result["aicanvas_archive"]) as archive:
        content = json.load(archive.extractfile("contents.json"))
        assert any(row["data"]["script"] == "保留台词" for row in content["episodes"])
    path.rename(path.with_name("ep001_audit_pending_draft.json"))
    with pytest.raises(InputValidationError, match="待审"):
        export_ai_canvas_bundle(project)
    assert not path.exists()
