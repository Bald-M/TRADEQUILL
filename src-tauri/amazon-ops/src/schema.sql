-- schema 12：亚马逊运营模块（技术方案 5.1）。
-- 每张表带 version、updated_by、updated_at、deleted，供 #71 团队同步使用。
CREATE TABLE ops_tasks (
    id TEXT PRIMARY KEY NOT NULL,
    module TEXT NOT NULL CHECK (module IN ('selection','cost','competitor','replenishment')),
    title TEXT NOT NULL,
    input TEXT NOT NULL CHECK (json_valid(input)),
    status TEXT NOT NULL,
    assignee TEXT,
    version INTEGER NOT NULL DEFAULT 1,
    updated_by TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    deleted INTEGER NOT NULL DEFAULT 0 CHECK (deleted IN (0,1))
);

CREATE TABLE ops_task_runs (
    id TEXT PRIMARY KEY NOT NULL,
    task_id TEXT NOT NULL REFERENCES ops_tasks(id),
    runner TEXT NOT NULL,
    started_at TEXT NOT NULL,
    ended_at TEXT,
    outcome TEXT NOT NULL CHECK (outcome IN ('running','succeeded','failed')),
    quota_used INTEGER NOT NULL DEFAULT 0 CHECK (quota_used >= 0),
    error TEXT,
    version INTEGER NOT NULL DEFAULT 1,
    updated_by TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    deleted INTEGER NOT NULL DEFAULT 0 CHECK (deleted IN (0,1)),
    CHECK ((outcome = 'running') = (ended_at IS NULL)),
    CHECK ((outcome = 'failed') = (error IS NOT NULL))
);
CREATE INDEX ops_task_runs_task ON ops_task_runs(task_id);

CREATE TABLE ops_evidence (
    id TEXT PRIMARY KEY NOT NULL,
    task_id TEXT REFERENCES ops_tasks(id),
    source TEXT NOT NULL,
    tool TEXT NOT NULL,
    arguments TEXT NOT NULL CHECK (json_valid(arguments)),
    response TEXT NOT NULL,
    response_hash TEXT NOT NULL,
    fetched_at TEXT NOT NULL,
    device TEXT NOT NULL,
    requested_by TEXT NOT NULL,
    quota_used INTEGER NOT NULL CHECK (quota_used >= 0),
    version INTEGER NOT NULL DEFAULT 1,
    updated_by TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    deleted INTEGER NOT NULL DEFAULT 0 CHECK (deleted IN (0,1))
);

CREATE TABLE ops_usage (
    id TEXT PRIMARY KEY NOT NULL,
    task_id TEXT REFERENCES ops_tasks(id),
    evidence_id TEXT REFERENCES ops_evidence(id),
    source TEXT NOT NULL,
    tool TEXT NOT NULL,
    used_by TEXT NOT NULL,
    quota_used INTEGER NOT NULL CHECK (quota_used >= 0),
    cached INTEGER NOT NULL CHECK (cached IN (0,1)),
    version INTEGER NOT NULL DEFAULT 1,
    updated_by TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    deleted INTEGER NOT NULL DEFAULT 0 CHECK (deleted IN (0,1)),
    CHECK (cached = 0 OR quota_used = 0)
);

-- 参数每次修改是新的一行，旧版本只读保留。
CREATE TABLE ops_params (
    id TEXT NOT NULL,
    version INTEGER NOT NULL CHECK (version >= 1),
    table_name TEXT NOT NULL,
    param_key TEXT NOT NULL,
    value_kind TEXT NOT NULL CHECK (value_kind IN ('number','json')),
    value TEXT NOT NULL,
    effective_from TEXT NOT NULL,
    effective_to TEXT,
    status TEXT NOT NULL CHECK (status IN ('draft','pending','active','voided')),
    document TEXT,
    entered_by TEXT NOT NULL,
    confirmed_by TEXT,
    confirmed_at TEXT,
    updated_by TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    deleted INTEGER NOT NULL DEFAULT 0 CHECK (deleted IN (0,1)),
    PRIMARY KEY (id, version)
);
CREATE INDEX ops_params_key ON ops_params(table_name, param_key);

CREATE TABLE ops_calculations (
    id TEXT PRIMARY KEY NOT NULL,
    task_id TEXT REFERENCES ops_tasks(id),
    kind TEXT NOT NULL,
    input TEXT NOT NULL CHECK (json_valid(input)),
    as_of TEXT NOT NULL,
    param_refs TEXT NOT NULL CHECK (json_valid(param_refs)),
    output TEXT NOT NULL CHECK (json_valid(output)),
    breakdown TEXT NOT NULL CHECK (json_valid(breakdown)),
    version INTEGER NOT NULL DEFAULT 1,
    updated_by TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    deleted INTEGER NOT NULL DEFAULT 0 CHECK (deleted IN (0,1))
);

CREATE TABLE ops_candidates (
    id TEXT PRIMARY KEY NOT NULL,
    task_id TEXT NOT NULL REFERENCES ops_tasks(id),
    marketplace TEXT NOT NULL,
    asin TEXT NOT NULL,
    title TEXT NOT NULL,
    version INTEGER NOT NULL DEFAULT 1,
    updated_by TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    deleted INTEGER NOT NULL DEFAULT 0 CHECK (deleted IN (0,1)),
    UNIQUE (task_id, marketplace, asin)
);

-- 每个数字恰好指向一条证据或一条计算记录。
CREATE TABLE ops_metrics (
    id TEXT PRIMARY KEY NOT NULL,
    candidate_id TEXT NOT NULL REFERENCES ops_candidates(id),
    name TEXT NOT NULL,
    value TEXT NOT NULL,
    unit TEXT NOT NULL,
    evidence_id TEXT REFERENCES ops_evidence(id),
    calculation_id TEXT REFERENCES ops_calculations(id),
    version INTEGER NOT NULL DEFAULT 1,
    updated_by TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    deleted INTEGER NOT NULL DEFAULT 0 CHECK (deleted IN (0,1)),
    CHECK ((evidence_id IS NULL) <> (calculation_id IS NULL)),
    UNIQUE (candidate_id, name)
);

CREATE TABLE ops_suggestions (
    id TEXT PRIMARY KEY NOT NULL,
    task_id TEXT REFERENCES ops_tasks(id),
    kind TEXT NOT NULL,
    params TEXT NOT NULL CHECK (json_valid(params)),
    basis TEXT NOT NULL CHECK (json_valid(basis)),
    status TEXT NOT NULL CHECK (status IN ('pending','accepted','modified','rejected')),
    final_params TEXT CHECK (final_params IS NULL OR json_valid(final_params)),
    decided_by TEXT,
    decided_at TEXT,
    reason TEXT,
    review_7d TEXT,
    review_14d TEXT,
    version INTEGER NOT NULL DEFAULT 1,
    updated_by TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    deleted INTEGER NOT NULL DEFAULT 0 CHECK (deleted IN (0,1)),
    CHECK ((status = 'pending') = (decided_by IS NULL)),
    CHECK ((status = 'modified') = (final_params IS NOT NULL))
);

-- updated_by / updated_at 即操作人和时间；version、deleted 固定，只为与其他表同构。
CREATE TABLE ops_audit_log (
    id TEXT PRIMARY KEY NOT NULL,
    action TEXT NOT NULL CHECK (action IN ('create','update')),
    entity TEXT NOT NULL,
    entity_id TEXT NOT NULL,
    entity_version INTEGER NOT NULL,
    detail TEXT CHECK (detail IS NULL OR json_valid(detail)),
    version INTEGER NOT NULL DEFAULT 1 CHECK (version = 1),
    updated_by TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    deleted INTEGER NOT NULL DEFAULT 0 CHECK (deleted = 0)
);
CREATE INDEX ops_audit_log_entity ON ops_audit_log(entity, entity_id);
CREATE TRIGGER ops_audit_log_no_update BEFORE UPDATE ON ops_audit_log
BEGIN SELECT RAISE(ABORT, 'append-only'); END;
CREATE TRIGGER ops_audit_log_no_delete BEFORE DELETE ON ops_audit_log
BEGIN SELECT RAISE(ABORT, 'append-only'); END;
-- INSERT OR REPLACE 的隐式删除默认不触发 DELETE 触发器，单独拦截。
CREATE TRIGGER ops_audit_log_no_replace BEFORE INSERT ON ops_audit_log
WHEN EXISTS (SELECT 1 FROM ops_audit_log WHERE id = NEW.id)
BEGIN SELECT RAISE(ABORT, 'append-only'); END;
