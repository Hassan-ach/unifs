pub(crate) const SCHEMA_VERSION: i64 = 4;

pub(crate) const SCHEMA_V1: &str = r#"
CREATE TABLE meta (
    key TEXT PRIMARY KEY NOT NULL,
    value BLOB NOT NULL
);

CREATE TABLE accounts (
    account_id BLOB PRIMARY KEY NOT NULL CHECK (length(account_id) = 16),
    provider TEXT NOT NULL CHECK (provider = 'gdrive'),
    display_identifier TEXT NOT NULL CHECK (length(display_identifier) BETWEEN 1 AND 320),
    status TEXT NOT NULL CHECK (status IN ('active', 'disconnected')),
    role TEXT NOT NULL CHECK (role IN ('master', 'secondary', 'backup')),
    total_capacity_bytes INTEGER CHECK (total_capacity_bytes IS NULL OR total_capacity_bytes >= 0),
    used_capacity_bytes INTEGER CHECK (used_capacity_bytes IS NULL OR used_capacity_bytes >= 0),
    provider_references BLOB NOT NULL
);

CREATE TRIGGER accounts_single_master_insert
BEFORE INSERT ON accounts
WHEN NEW.role = 'master' AND EXISTS (SELECT 1 FROM accounts WHERE role = 'master')
BEGIN
    SELECT RAISE(ABORT, 'accounts.master_exists');
END;

CREATE TRIGGER accounts_single_master_update
BEFORE UPDATE OF role ON accounts
WHEN NEW.role = 'master' AND EXISTS (
    SELECT 1 FROM accounts WHERE role = 'master' AND account_id <> NEW.account_id
)
BEGIN
    SELECT RAISE(ABORT, 'accounts.master_exists');
END;

CREATE TABLE nodes (
    node_id BLOB PRIMARY KEY NOT NULL CHECK (length(node_id) = 16),
    parent_id BLOB REFERENCES nodes (node_id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK (kind IN ('file', 'folder')),
    name TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 255),
    created_at INTEGER NOT NULL,
    modified_at INTEGER NOT NULL CHECK (modified_at >= created_at),
    mime_type TEXT CHECK (mime_type IS NULL OR length(mime_type) BETWEEN 1 AND 255),
    size_bytes INTEGER CHECK (size_bytes IS NULL OR size_bytes >= 0),
    stored_size_bytes INTEGER CHECK (stored_size_bytes IS NULL OR stored_size_bytes >= 0),
    encryption_mode TEXT NOT NULL CHECK (encryption_mode IN ('encrypted', 'plain')),
    key_version INTEGER NOT NULL CHECK (key_version > 0),
    provider_hash BLOB,
    app_hash BLOB CHECK (app_hash IS NULL OR length(app_hash) = 32),
    status TEXT NOT NULL CHECK (status IN ('complete', 'flagged', 'deleting', 'pending')),
    media_metadata BLOB,
    thumb_ref TEXT CHECK (thumb_ref IS NULL OR length(thumb_ref) > 0),
    CHECK ((kind = 'file' AND mime_type IS NOT NULL) OR (kind = 'folder' AND mime_type IS NULL)),
    CHECK (kind = 'file' OR status = 'complete'),
    CHECK (kind = 'folder' OR status NOT IN ('complete', 'flagged') OR stored_size_bytes IS NOT NULL),
    CHECK (parent_id IS NOT NULL OR kind = 'folder')
);

CREATE UNIQUE INDEX nodes_single_root ON nodes (kind) WHERE parent_id IS NULL;
CREATE INDEX nodes_parent_index ON nodes (parent_id);

CREATE TRIGGER nodes_parent_kind_insert
BEFORE INSERT ON nodes
WHEN NEW.parent_id IS NOT NULL
BEGIN
    SELECT RAISE(ABORT, 'parent_not_a_folder')
    WHERE NOT EXISTS (
        SELECT 1 FROM nodes WHERE node_id = NEW.parent_id AND kind = 'folder'
    );
END;

CREATE TRIGGER nodes_parent_kind_update
BEFORE UPDATE OF parent_id ON nodes
WHEN NEW.parent_id IS NOT NULL
BEGIN
    SELECT RAISE(ABORT, 'parent_not_a_folder')
    WHERE NOT EXISTS (
        SELECT 1 FROM nodes WHERE node_id = NEW.parent_id AND kind = 'folder'
    );
END;

CREATE TABLE parts (
    file_id BLOB NOT NULL REFERENCES nodes (node_id) ON DELETE CASCADE,
    part_index INTEGER NOT NULL CHECK (part_index >= 0),
    byte_offset INTEGER NOT NULL CHECK (byte_offset >= 0),
    byte_length INTEGER NOT NULL CHECK (byte_length > 0),
    account_id BLOB NOT NULL REFERENCES accounts (account_id) ON DELETE RESTRICT,
    provider_object_id TEXT NOT NULL CHECK (length(provider_object_id) <= 256),
    cloud_object_name TEXT NOT NULL CHECK (length(cloud_object_name) = 32),
    provider_hash BLOB,
    app_hash BLOB CHECK (app_hash IS NULL OR length(app_hash) = 32),
    provider_modified_at TEXT NOT NULL,
    provider_modified_ms INTEGER,
    status TEXT NOT NULL CHECK (status IN ('pending', 'complete', 'verified', 'deleting')),
    PRIMARY KEY (file_id, part_index)
);

CREATE INDEX parts_account_index ON parts (account_id);

CREATE TRIGGER parts_file_kind_insert
BEFORE INSERT ON parts
BEGIN
    SELECT RAISE(ABORT, 'part_not_a_file')
    WHERE NOT EXISTS (
        SELECT 1 FROM nodes WHERE node_id = NEW.file_id AND kind = 'file'
    );
END;

CREATE TRIGGER parts_file_kind_update
BEFORE UPDATE OF file_id ON parts
BEGIN
    SELECT RAISE(ABORT, 'part_not_a_file')
    WHERE NOT EXISTS (
        SELECT 1 FROM nodes WHERE node_id = NEW.file_id AND kind = 'file'
    );
END;

CREATE TABLE journal (
    operation_id BLOB PRIMARY KEY NOT NULL CHECK (length(operation_id) = 16),
    kind TEXT NOT NULL CHECK (kind IN (
        'vault_apply',
        'rebuild',
        'upload',
        'delete',
        'migration',
        'password_change',
        'vault_key_rotation',
        'recovery_set_replacement',
        'master_account_move'
    )),
    state TEXT NOT NULL CHECK (state IN ('pending', 'applied', 'failed')),
    payload BLOB NOT NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL CHECK (updated_at >= created_at)
);

CREATE INDEX journal_state_index ON journal (state, created_at);

CREATE TABLE reservations (
    transaction_id BLOB NOT NULL CHECK (length(transaction_id) = 16),
    account_id BLOB NOT NULL REFERENCES accounts (account_id) ON DELETE CASCADE,
    reserved_bytes INTEGER NOT NULL CHECK (reserved_bytes >= 0),
    PRIMARY KEY (transaction_id, account_id)
);

CREATE INDEX reservations_account_index ON reservations (account_id);

CREATE TABLE sync_state (
    key TEXT PRIMARY KEY NOT NULL,
    value TEXT NOT NULL
);

CREATE VIRTUAL TABLE node_names USING fts5 (
    node_id UNINDEXED,
    name,
    tokenize = 'unicode61'
);

CREATE TRIGGER node_names_insert
AFTER INSERT ON nodes
BEGIN
    INSERT INTO node_names (node_id, name)
    VALUES (lower(hex(NEW.node_id)), NEW.name);
END;

CREATE TRIGGER node_names_delete
AFTER DELETE ON nodes
BEGIN
    DELETE FROM node_names WHERE node_id = lower(hex(OLD.node_id));
END;

CREATE TRIGGER node_names_update
AFTER UPDATE OF name ON nodes
BEGIN
    DELETE FROM node_names WHERE node_id = lower(hex(OLD.node_id));
    INSERT INTO node_names (node_id, name)
    VALUES (lower(hex(NEW.node_id)), NEW.name);
END;
"#;

pub(crate) const SCHEMA_V2: &str = r#"
CREATE TABLE command_results (
    request_id BLOB PRIMARY KEY NOT NULL CHECK (length(request_id) = 16),
    completed_at INTEGER NOT NULL
);
"#;

pub(crate) const SCHEMA_V3: &str = r#"
CREATE TABLE recovery_ack (
    vault_id BLOB PRIMARY KEY NOT NULL CHECK (length(vault_id) = 16),
    acknowledged INTEGER NOT NULL CHECK (acknowledged IN (0, 1))
);
"#;

const ACCOUNTS_REBUILD: &str = r#"
CREATE TABLE accounts_v4 (
    account_id BLOB PRIMARY KEY NOT NULL CHECK (length(account_id) = 16),
    provider TEXT NOT NULL CHECK (provider = '{PROVIDER}'),
    display_identifier TEXT NOT NULL CHECK (length(CAST(display_identifier AS BLOB)) BETWEEN 1 AND 320),
    status TEXT NOT NULL CHECK (status IN ('active', 'disconnected')),
    role TEXT NOT NULL CHECK (role IN ('master', 'secondary', 'backup')),
    total_capacity_bytes INTEGER CHECK (total_capacity_bytes IS NULL OR total_capacity_bytes >= 0),
    used_capacity_bytes INTEGER CHECK (used_capacity_bytes IS NULL OR used_capacity_bytes >= 0),
    provider_references BLOB NOT NULL
);

INSERT INTO accounts_v4 (
    account_id, provider, display_identifier, status, role,
    total_capacity_bytes, used_capacity_bytes, provider_references
)
SELECT
    account_id, provider, display_identifier, status, role,
    total_capacity_bytes, used_capacity_bytes, provider_references
FROM accounts;

DROP TABLE accounts;

ALTER TABLE accounts_v4 RENAME TO accounts;

CREATE TRIGGER accounts_single_master_insert
BEFORE INSERT ON accounts
WHEN NEW.role = 'master' AND EXISTS (SELECT 1 FROM accounts WHERE role = 'master')
BEGIN
    SELECT RAISE(ABORT, 'accounts.master_exists');
END;

CREATE TRIGGER accounts_single_master_update
BEFORE UPDATE OF role ON accounts
WHEN NEW.role = 'master' AND EXISTS (
    SELECT 1 FROM accounts WHERE role = 'master' AND account_id <> NEW.account_id
)
BEGIN
    SELECT RAISE(ABORT, 'accounts.master_exists');
END;
"#;

pub(crate) fn accounts_rebuild_sql(provider: &str) -> String {
    ACCOUNTS_REBUILD.replace("{PROVIDER}", provider)
}

pub(crate) const LOCAL_SCHEMA_V1: &str = include_str!("local_schema.sql");
