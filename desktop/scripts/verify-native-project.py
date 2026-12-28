"""Read-only contract check for a fresh, unopened NovelWriter folder export."""
import argparse
from contextlib import closing
import hashlib
import json
from pathlib import Path
import re
import sqlite3
import sys
import tarfile
import unicodedata


CANVAS = Path(__file__).resolve().parents[3] / "AI-Canvas-tauri"
UUID = r"[a-f0-9]{8}-[a-f0-9]{4}-4[a-f0-9]{3}-[89ab][a-f0-9]{3}-[a-f0-9]{12}"
PREFIX = {"project": "p2", "episode": "e2", "canvas": "c2", "storage-root": "r2"}


def check(ok, message):
    if not ok:
        raise ValueError(message)


def safe_path(name):
    normalized = unicodedata.normalize("NFC", name)
    check(0 < len(normalized.encode("utf-16-le")) <= 2048, "bad relative path length")
    for part in normalized.split("/"):
        check(part and part[-1] not in ". " and not re.search(r'[<>:"|?*\\\x00-\x1f]', part)
              and not re.match(r"^(con|prn|aux|nul|com[0-9]|lpt[0-9])(?:\.|$)", part, re.I),
              "unsafe relative path")
    return normalized.lower()


def plain_file(root, name):
    safe_path(name)
    path = root
    for part in name.split("/"):
        path /= part
        check(not path.is_symlink(), "symbolic link in export")
    check(path.is_file() and root in path.resolve(strict=True).parents, f"not a local file: {name}")
    return path


def read_archive(path):
    if not path:
        return None
    with tarfile.open(path, "r|gz") as archive:
        data = {}
        for member in archive:
            if member.name not in ("exchange.json", "video-editor.json", "manifest.json"):
                continue
            check(member.isfile() and member.name not in data and member.size <= 128 * 1024 ** 2,
                  "bad archive entry")
            data[member.name] = json.load(archive.extractfile(member))
    check(data["manifest.json"]["formatVersion"] == 4, "expected V4 archive")
    return data


def parse_entry(root, source):
    file = plain_file(root, "project.aicproj")
    check(file.stat().st_size <= 65536, "oversized manifest")
    m = json.loads(file.read_text(encoding="utf-8"))
    expected = {"format", "schemaVersion", "projectId", "name", "kind", "db", "updatedAt"}
    check(set(m) in (expected, expected | {"cover"}), "invalid manifest keys")
    check(m["format"] == "ai-canvas-project" and m["schemaVersion"] == 1
          and m["kind"] == "series" and m["db"] == ".aicanvas/project.db"
          and type(m["updatedAt"]) is int and m["updatedAt"] > 0
          and re.fullmatch("p2-" + UUID, m["projectId"]), "unsupported manifest")
    check(0 < len(m["name"].strip()) <= 256 and not any(unicodedata.category(c) == "Cc" for c in m["name"]),
          "invalid project name")
    if m.get("cover"):
        check(m["cover"] == ".aicanvas/cover.webp", "invalid cover path")
        plain_file(root, m["cover"])
    rust = (source / "manifest.rs").read_text(encoding="utf-8")
    for name, value in [("MANIFEST_FORMAT", m["format"]), ("MANIFEST_SCHEMA_VERSION", "1"),
                        ("EXPECTED_DB_RELATIVE", m["db"]), ("MANIFEST_FILE_NAME", file.name)]:
        check(re.search(rf'const {name}: [^=]+?= "?{re.escape(value)}"?;', rust),
              f"manifest source contract changed: {name}")
    return m


def schema(db):
    # Table-level and inline foreign keys compile to the same constraints.
    result = {}
    for kind, name, table, sql in db.execute(
            "SELECT type,name,tbl_name,sql FROM sqlite_master WHERE name NOT LIKE 'sqlite_%'"):
        check(re.fullmatch(r"[a-z_0-9]+", name) and kind in ("table", "index"), "unexpected SQLite object")
        if kind == "index":
            result[kind, name] = (table, re.sub(r"\s+", "", sql).lower())
        else:
            check(not re.search(r"\b(?:CHECK|VIRTUAL|GENERATED|STRICT)\b", sql, re.I), "unexpected constraint")
            columns = tuple(map(tuple, db.execute(f"PRAGMA table_info({name})")))
            foreign = tuple(map(tuple, db.execute(f"PRAGMA foreign_key_list({name})")))
            indices = sorted(tuple(i)[1:] for i in db.execute(f"PRAGMA index_list({name})"))
            keys = [tuple(map(tuple, db.execute("SELECT * FROM pragma_index_info(?)", (i[0],)))) for i in indices]
            result[kind, name] = (columns, foreign, indices, keys)
    return result


def check_db(db, source, manifest):
    db.execute("PRAGMA query_only=ON")
    db.execute("PRAGMA trusted_schema=OFF")
    rust = (source / "database.rs").read_text(encoding="utf-8")
    match = re.search(r'const SCHEMA_V1_DDL: &str = r#"(.*?)"#;', rust, re.S)
    check(match and re.search(r"const DB_SCHEMA_VERSION: i64 = 1;", rust), "unsupported database source")
    with closing(sqlite3.connect(":memory:")) as reference:
        for statement in match[1].split(";"):
            if statement.strip():
                check(re.match(r"\s*CREATE (TABLE|INDEX) IF NOT EXISTS ", statement), "unexpected DDL")
                reference.execute(statement)
        expected, actual = schema(reference), schema(db)
        diffs = sorted(k[1] for k in expected.keys() | actual.keys() if expected.get(k) != actual.get(k))
        check(not diffs, f"schema mismatch: {diffs}")
    check(db.execute("PRAGMA quick_check(1)").fetchone()[0] == "ok", "SQLite quick_check")
    check(not db.execute("PRAGMA foreign_key_check").fetchone(), "foreign key mismatch")
    meta = dict(db.execute("SELECT key,value FROM meta"))
    check(meta["project_id"] == manifest["projectId"] and meta["schema_version"] == "1"
          and int(meta["change_revision"]) >= 0, "meta mismatch or incomplete publication")
    return len(actual)


def single(db, query, params=()):
    rows = db.execute(query, params).fetchmany(2)
    check(len(rows) == 1, f"expected one result for {query}")
    return rows[0]


def exchange(db, pid, root, archive):
    row = single(db, "SELECT kind,payload_json FROM exchange_records WHERE record_key=?", (pid,))
    payload = json.loads(row["payload_json"])
    check(row["kind"] == "native-project-exchange" and payload["projectId"] == pid, "missing baseline")
    state = payload["exchange"]
    bundle = state["bundle"]
    check(set(state) == {"lineageId", "localHead", "stateVersion", "bundle", "identities", "fileBindings", "published"}
          and state["localHead"] == bundle["head"] and state["stateVersion"] == 1
          and state["lineageId"] == bundle["lineageId"] and state["published"] == []
          and bundle["version"] == 2 and bundle["head"]["canonicalVersion"] == 2, "bad exchange state")
    if archive:
        check(bundle == archive["exchange.json"], "archive lineage or contents diverged")
    heads = [r for r in bundle["revisions"] if r["revisionId"] == bundle["head"]["revisionId"]]
    check(len(heads) == 1, "ambiguous exchange head")
    snap = heads[0]["snapshot"]
    check(snap["lineageId"] == state["lineageId"] and snap["canonicalVersion"] == 2, "foreign snapshot")
    ids = {kind: {} for kind in PREFIX}
    for m in state["identities"]:
        kind, target = m["kind"], m["localId"]
        check(re.fullmatch(PREFIX[kind] + "-" + UUID, target) and target not in ids[kind].values()
              and m["sourceId"] not in ids[kind], f"invalid {kind} mapping")
        ids[kind][m["sourceId"]] = target
    check(ids["project"] == {snap["rootProjectId"]: pid}, "bad project mapping")
    for kind in ("episode", "canvas"):
        check(set(ids[kind]) == {e["id"] for e in snap["entities"] if e["kind"] == kind},
              f"{kind} identity mapping diverged")
    media = {m["id"]: m for m in snap["media"]}
    files = {e["id"]: e["data"] for e in snap["entities"] if e["kind"] == "file"}
    paths = set()
    for binding in state["fileBindings"]:
        f = files.pop(binding["id"])
        check(binding["rootRef"] in ids["storage-root"] and binding["rootRef"] == f["rootRef"]
              and binding["relativePath"] == f["relativePath"], "file binding mismatch")
        safe_path(binding["relativePath"])
        rel = binding["localRelativePath"]
        key = safe_path(rel)
        check(key not in paths, "duplicate local path")
        paths.add(key)
        path = plain_file(root, rel)
        descriptor = media[f["mediaId"]]
        check(descriptor["bytes"] == path.stat().st_size, f"length mismatch: {rel}")
        sha = hashlib.sha256()
        with path.open("rb") as stream:
            for chunk in iter(lambda: stream.read(1024 * 1024), b""):
                sha.update(chunk)
        check(sha.hexdigest() == descriptor["sha256"], f"SHA-256 mismatch: {rel}")
    check(not files, "missing file bindings")
    return ids, {b["localRelativePath"] for b in state["fileBindings"]}, snap


def references(value, storage, paths, key=""):
    if isinstance(value, dict):
        for field, child in value.items():
            references(child, storage, paths, field)
    elif isinstance(value, list):
        for child in value:
            references(child, storage, paths, key)
    elif isinstance(value, str) and value:
        if key in ("relativePath", "imageRelativePath", "mattingMaskRelativePath",
                   "annotationRelativePath", "directorCaptureRelativePaths"):
            check(value in paths, f"unbound {key}: {value}")
        if key in ("storageRootRef", "mattingMaskStorageRootRef", "annotationStorageRootRef"):
            check(value == storage, f"unmapped {key}")
        check(key not in ("filePath", "imageFilePath"), "absolute runtime reference")


def graph_check(graph, eps):
    nodes = {n["id"] for n in graph["nodes"]}
    check(len(nodes) == len(graph["nodes"]) and graph["revision"] == 0, "story graph identity")
    for item in graph["nodes"] + graph["edges"]:
        refs = item["episodeIds"] + [e["episodeId"] for e in item["evidence"]]
        refs += [item[k] for k in ("fromEpisodeId", "toEpisodeId") if item.get(k)]
        check(set(refs) <= eps, "story graph points to a foreign episode")
    for edge in graph["edges"]:
        check({edge["source"], edge["target"]} <= nodes, "dangling story graph edge")
    return len(nodes)


def business(db, manifest, ids, paths, snap):
    project = single(db, "SELECT * FROM project_root")
    pid = manifest["projectId"]
    storage = project["storage_root_ref"]
    folder = f"project-{pid}"
    check(project["id"] == pid and project["kind"] == manifest["kind"] and project["name"] == manifest["name"]
          and project["data_folder"] == folder and set(ids["storage-root"].values()) == {storage},
          "project_root or logical storage root mismatch")
    check(json.loads(project["storage_bindings_json"]) == [dict(rootRef=storage, folderName=folder,
          sourceRecordIds=[], source="project-managed")], "invalid storage binding")
    content = single(db, "SELECT * FROM project_content")
    check(content["project_id"] == pid, "project_content owner")
    eps = {e["id"]: e["canvas_id"] for e in db.execute("SELECT * FROM episodes")}
    check(set(eps) == set(ids["episode"].values()) and eps, "missing episode")
    check({r[0] for r in db.execute("SELECT episode_id FROM episode_contents")} == set(eps), "episode contents")
    graph_nodes = graph_check(json.loads(content["story_graph_json"]), set(eps)) if content["story_graph_json"] else 0
    for table in ("project_root", "project_content", "episodes", "episode_contents", "canvases"):
        for row in db.execute(f"SELECT * FROM {table}"):
            if "project_id" in row.keys():
                check(row["project_id"] == pid, f"{table} owner")
            if "storage_root_ref" in row.keys():
                check(row["storage_root_ref"] == storage, f"{table} storage")
            for key in row.keys():
                if key.endswith("_json") and row[key] is not None:
                    references(json.loads(row[key]), storage, paths)
    canvas_heads = {ids["canvas"][e["id"]]: e["data"] for e in snap["entities"] if e["kind"] == "canvas"}
    nodes = {}
    for c in db.execute("SELECT * FROM canvases"):
        cid = c["id"]
        check(eps[c["episode_id"]] == cid, "episode / canvas mismatch")
        check(ids["episode"][canvas_heads[cid]["episodeId"]] == c["episode_id"], "wrong episode mapping")
        for kind in ("node", "edge", "group"):
            order = json.loads(c[kind + "_order_json"])
            check(order == canvas_heads[cid][kind + "sIds"], f"{kind} order differs from exchange")
            rows = list(db.execute(f"SELECT {kind}_id,payload_json FROM canvas_{kind}s WHERE canvas_id=?", (cid,)))
            check(len(order) == len(rows) and set(order) == {r[0] for r in rows}, f"broken {kind} order")
            if kind == "node":
                nodes[cid] = set(order)
            for ident, raw in rows:
                item = json.loads(raw)
                check(item["id"] == ident, f"{kind} id mismatch")
                references(item, storage, paths)
                if kind == "edge":
                    check({item["source"], item["target"]} <= nodes[cid], "dangling canvas edge")
    check(set(nodes) == set(ids["canvas"].values()) == set(eps.values()), "missing canvas")
    check(project["last_opened_canvas_id"] is None or project["last_opened_canvas_id"] in nodes,
          "unknown last opened canvas")
    for e in snap["entities"]:
        if e["kind"] == "episode":
            eid = ids["episode"][e["id"]]
            check(eps[eid] == ids["canvas"][e["data"]["canvasId"]], "wrong canvas mapping")
            body = single(db, "SELECT script,outline FROM episode_contents WHERE episode_id=?", (eid,))
            for key in ("script", "outline"):
                check(body[key] == e["data"]["content"].get(key), f"episode {key} differs from exchange")
    return nodes, graph_nodes


def editors(db, ids, nodes, archive, required):
    records = {}
    for row in db.execute("SELECT * FROM video_editor_projects"):
        data = json.loads(row["payload_json"])
        cid, nid = row["canvas_id"], row["node_id"]
        check(nid in nodes[cid] and data["projectId"] == cid and data["nodeId"] == nid
              and row["id"] == data["id"] == f"{cid}::{nid}" and data["schemaVersion"] == 1,
              "editor identity")
        tracks = data["tracks"]
        check(tracks and all(t["kind"] == "video" and t["clips"] == [] for t in tracks), "editor not blank")
        records[data["id"]] = data
    if archive:
        expected = {}
        for item in archive.get("video-editor.json", {}).get("records", []):
            cid = ids["canvas"][item["projectId"]]
            target = cid + "::" + item["nodeId"]
            expected[target] = dict(item, id=target, projectId=cid)
        check(expected == records, "editor diverged from V4")
    check(len(records) == 1 if required else len(records) <= 1, "unexpected editor count")
    return len(records)


def run(args):
    path = args.project.absolute()
    root = path if path.is_dir() else path.parent
    check(path == root or path.name == "project.aicproj", "select a project directory or project.aicproj")
    check(not any(p.is_symlink() for p in [root, *root.parents] if str(p) not in ("/tmp", "/var", "/etc")),
          "project path contains a symlink")
    root = root.resolve(strict=True)
    source = args.canvas_root / "src-tauri/src/files/project_store"
    manifest = parse_entry(root, source)
    database = plain_file(root, manifest["db"])
    for suffix in ("-wal", "-shm", "-journal"):
        check(not Path(str(database) + suffix).exists(), "use a fresh closed export without SQLite sidecars")
    archive = read_archive(args.archive)
    with closing(sqlite3.connect(database.as_uri() + "?mode=ro&immutable=1", uri=True)) as db:
        db.row_factory = sqlite3.Row
        objects = check_db(db, source, manifest)
        ids, paths, snapshot = exchange(db, manifest["projectId"], root, archive)
        nodes, graph_nodes = business(db, manifest, ids, paths, snapshot)
        count = editors(db, ids, nodes, archive, args.require_editor)
        print(json.dumps(dict(ok=True, schemaObjects=objects, canvases=len(nodes), media=len(paths),
                              nodes=sum(map(len, nodes.values())), storyNodes=graph_nodes,
                              editors=count, archiveMatched=bool(archive))))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("project", type=Path)
    parser.add_argument("--canvas-root", type=Path, default=CANVAS)
    parser.add_argument("--archive", type=Path)
    parser.add_argument("--require-editor", action="store_true")
    try:
        run(parser.parse_args())
    except (ValueError, OSError, sqlite3.Error, tarfile.TarError, LookupError, TypeError) as exc:
        print(json.dumps(dict(ok=False, error=str(exc)), ensure_ascii=False), file=sys.stderr)
        sys.exit(1)
