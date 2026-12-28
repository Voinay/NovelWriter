-- NovelWriter 直开工程，AI Canvas SQLite v1（对照 0.12.1）。
-- 仅建空库。重复建表应报错，避免覆盖已有项目、消费凭据或生成任务。
CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE project_root (
    id TEXT PRIMARY KEY, name TEXT NOT NULL, kind TEXT NOT NULL,
    created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL, epoch INTEGER NOT NULL,
    data_folder TEXT NOT NULL, storage_root_ref TEXT NOT NULL, storage_bindings_json TEXT NOT NULL,
    default_settings_json TEXT, last_opened_canvas_id TEXT
);
CREATE TABLE project_content (
    project_id TEXT PRIMARY KEY, original_work_json TEXT, script TEXT,
    story_graph_json TEXT, drama_assets_json TEXT, standalone_creative_json TEXT,
    rev_source INTEGER NOT NULL DEFAULT 0, rev_script INTEGER NOT NULL DEFAULT 0,
    rev_story_graph INTEGER NOT NULL DEFAULT 0, rev_assets INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE episodes (
    id TEXT PRIMARY KEY, project_id TEXT NOT NULL, canvas_id TEXT NOT NULL, name TEXT NOT NULL,
    order_rank INTEGER NOT NULL, display_no INTEGER,
    created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL,
    epoch INTEGER NOT NULL, revision INTEGER NOT NULL, settings_policy_json TEXT NOT NULL,
    creation_profile_json TEXT, team_profile_override_json TEXT
);
CREATE INDEX idx_episodes_order_rank ON episodes(order_rank);
CREATE TABLE episode_contents (
    episode_id TEXT PRIMARY KEY, outline TEXT, script TEXT, script_file_json TEXT,
    creative_json TEXT, asset_roster_json TEXT, revision INTEGER NOT NULL DEFAULT 0,
    storage_root_ref TEXT NOT NULL
);

-- 每个画布内，节点、边、分组分别有自己的 ID 空间及展示顺序。
CREATE TABLE canvases (
    id TEXT PRIMARY KEY, project_id TEXT NOT NULL, episode_id TEXT, storage_root_ref TEXT NOT NULL,
    epoch INTEGER NOT NULL DEFAULT 0, revision INTEGER NOT NULL DEFAULT 0,
    revision_scope TEXT NOT NULL DEFAULT 'project',
    node_order_json TEXT NOT NULL DEFAULT '[]', edge_order_json TEXT NOT NULL DEFAULT '[]',
    group_order_json TEXT NOT NULL DEFAULT '[]'
);
CREATE INDEX idx_canvases_episode ON canvases(episode_id);
CREATE TABLE canvas_nodes (
    canvas_id TEXT NOT NULL REFERENCES canvases(id) ON DELETE CASCADE,
    node_id TEXT NOT NULL, payload_json TEXT NOT NULL, updated_at INTEGER NOT NULL,
    PRIMARY KEY(canvas_id,node_id)
);
CREATE TABLE canvas_edges (
    canvas_id TEXT NOT NULL REFERENCES canvases(id) ON DELETE CASCADE,
    edge_id TEXT NOT NULL, payload_json TEXT NOT NULL, PRIMARY KEY(canvas_id,edge_id)
);
CREATE TABLE canvas_groups (
    canvas_id TEXT NOT NULL REFERENCES canvases(id) ON DELETE CASCADE,
    group_id TEXT NOT NULL, payload_json TEXT NOT NULL, PRIMARY KEY(canvas_id,group_id)
);

-- 项目交换及传输日志。
CREATE TABLE retired_ids (id TEXT PRIMARY KEY, payload_json TEXT NOT NULL);
CREATE TABLE exchange_records (
    record_key TEXT PRIMARY KEY, kind TEXT NOT NULL, canvas_id TEXT, node_id TEXT, status TEXT,
    conversation_id TEXT, message_id TEXT, payload_json TEXT NOT NULL
);
CREATE INDEX idx_exchange_kind_canvas_node ON exchange_records(kind,canvas_id,node_id);
CREATE INDEX idx_exchange_kind_status_canvas ON exchange_records(kind,status,canvas_id);
CREATE INDEX idx_exchange_kind_msg ON exchange_records(kind,canvas_id,conversation_id,message_id);
CREATE TABLE transfer_journal (
    operation_id TEXT PRIMARY KEY, kind TEXT NOT NULL, mode TEXT, phase TEXT, payload_json TEXT NOT NULL
);
CREATE INDEX idx_transfer_kind_mode_phase ON transfer_journal(kind,mode,phase);

-- 剪辑、输出历史及媒体引用。
CREATE TABLE video_editor_projects (
    id TEXT PRIMARY KEY, canvas_id TEXT NOT NULL, node_id TEXT, updated_at INTEGER NOT NULL,
    payload_json TEXT NOT NULL
);
CREATE INDEX idx_video_editor_node ON video_editor_projects(node_id);
CREATE INDEX idx_video_editor_canvas_updated ON video_editor_projects(canvas_id,updated_at);
CREATE TABLE output_history (
    id TEXT PRIMARY KEY, canvas_id TEXT NOT NULL, node_id TEXT, timestamp INTEGER NOT NULL,
    payload_json TEXT NOT NULL
);
CREATE INDEX idx_output_history_node ON output_history(node_id);
CREATE INDEX idx_output_history_canvas_ts ON output_history(canvas_id,timestamp,id);
CREATE TABLE visual_descriptions (
    id TEXT PRIMARY KEY, fingerprint TEXT NOT NULL UNIQUE, updated_at INTEGER NOT NULL,
    payload_json TEXT NOT NULL
);
CREATE TABLE project_assets (
    asset_id TEXT PRIMARY KEY, root_ref TEXT NOT NULL, relative_path TEXT NOT NULL,
    fingerprint TEXT, meta_json TEXT NOT NULL, UNIQUE(root_ref,relative_path)
);
CREATE INDEX idx_project_assets_fingerprint ON project_assets(fingerprint);
CREATE TABLE project_kv (
    key TEXT PRIMARY KEY, category TEXT NOT NULL, payload_json TEXT NOT NULL
);
CREATE INDEX idx_project_kv_category ON project_kv(category);

-- 即使没有对话或代理任务，AI Canvas 也可在首次打开时查询这些表。
CREATE TABLE chat_conversations (
    id TEXT PRIMARY KEY, scope_id TEXT NOT NULL, updated_at INTEGER NOT NULL,
    deleted_at INTEGER, pinned INTEGER NOT NULL DEFAULT 0, payload_json TEXT NOT NULL
);
CREATE INDEX idx_chat_conv_scope_updated ON chat_conversations(scope_id,updated_at);
CREATE INDEX idx_chat_conv_deleted ON chat_conversations(deleted_at);
CREATE TABLE chat_messages (
    id TEXT PRIMARY KEY, conversation_id TEXT NOT NULL, sequence INTEGER NOT NULL,
    request_id TEXT, payload_json TEXT NOT NULL
);
CREATE INDEX idx_chat_msg_conv_seq ON chat_messages(conversation_id,sequence);
CREATE INDEX idx_chat_msg_request ON chat_messages(request_id);
CREATE TABLE agent_tasks (
    id TEXT PRIMARY KEY, scope_id TEXT NOT NULL, conversation_id TEXT NOT NULL, status TEXT NOT NULL,
    updated_at INTEGER NOT NULL, payload_json TEXT NOT NULL
);
CREATE INDEX idx_agent_tasks_status ON agent_tasks(status);
CREATE INDEX idx_agent_tasks_scope_updated ON agent_tasks(scope_id,updated_at);
CREATE INDEX idx_agent_tasks_conv_updated ON agent_tasks(conversation_id,updated_at);
CREATE TABLE project_memories (
    id TEXT PRIMARY KEY, updated_at INTEGER NOT NULL, conversation_id TEXT, payload_json TEXT NOT NULL
);
CREATE INDEX idx_project_memories_conv ON project_memories(conversation_id);
CREATE INDEX idx_project_memories_updated ON project_memories(updated_at);
