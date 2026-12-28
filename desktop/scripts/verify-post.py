"""Replay existing EP1 takes against the desktop exporter in a disposable workspace."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]


def probe(path):
    result = subprocess.check_output([
        "ffprobe", "-v", "error", "-protocol_whitelist", "file",
        "-show_entries", "format=duration:stream=codec_name,codec_type,width,height",
        "-of", "json", path,
    ], timeout=30)
    media = json.loads(result)
    streams = {s["codec_type"]: s for s in media["streams"]}
    picture = streams.get("video", {})
    return dict(duration=float(media["format"]["duration"]), decodable=bool(picture),
                width=picture.get("width"), height=picture.get("height"),
                audioCodec=streams.get("audio", {}).get("codec_name"))


def run(workspace, slug, movies):
    if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9_-]{0,63}", slug):
        raise ValueError("invalid project slug")
    project = ROOT / "projects" / slug
    ep = next(e for e in json.loads((project / "drama/drama_pack.json").read_text())["episodes"]
              if e.get("episode_num", 1) == 1)
    if len(ep["video_15s_blocks"]) != len(movies):
        raise ValueError("pass exactly one file per EP1 generation task, in order")
    (workspace / ".isolated").touch()
    copy = workspace / "projects/post_test"
    (copy / "drama").mkdir(parents=True)
    for name in ("project.json", "story_bible.json", "drama/drama_pack.json",
                 "drama/styled_assets.json", "drama/voice_casting.json", "drama/music_pack.json"):
        if (project / name).is_file():
            shutil.copyfile(project / name, copy / name)
    for name in ("chapters", "drama/reference_images"):
        if (project / name).is_dir():
            shutil.copytree(project / name, copy / name)
    paths = {f"node-ep-001-video-{i:02}": str(f.resolve(strict=True)) for i, f in enumerate(movies, 1)}
    for name in ("bgm_library", "sfx_library"):
        if not (ROOT / name).exists():
            (workspace / name).mkdir()
            continue
        shutil.copytree(ROOT / name, workspace / name)
        for f in (workspace / name).rglob("*"):
            if f.is_file() and f.suffix.lower() in (".mp3", ".wav", ".ogg", ".m4a", ".flac"):
                with f.open("rb") as stream:
                    digest = hashlib.sha256()
                    for chunk in iter(lambda: stream.read(1024 * 1024), b""):
                        digest.update(chunk)
                    paths[digest.hexdigest()] = str(f)
    (workspace / "paths.json").write_text(json.dumps(paths))
    (workspace / "probes.json").write_text(json.dumps({k: probe(v) for k, v in paths.items()}))
    subprocess.run(["cargo", "test", "--offline", "--lib", "files::post::tests::local_fixture",
                    "--", "--ignored"], check=True, cwd=ROOT / "desktop/src-tauri",
                   env=dict(os.environ, NW_POST_FIXTURE=str(workspace)))
    result = json.loads((workspace / "result.json").read_text())
    print(json.dumps(dict(plan=result["receipt"]["post"], tracks=result["edit"]["tracks"]),
                     ensure_ascii=False, indent=2))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("slug")
    parser.add_argument("movies", type=Path, nargs="+")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="nw-auto-post-") as tmp:
        run(Path(tmp).resolve(), args.slug, args.movies)
