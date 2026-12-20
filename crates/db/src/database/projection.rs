use std::collections::BTreeMap;

use types::{AccountId, AccountRecord, NodeId, PartRecord};

use crate::error::Error;
use crate::model::{NodeRow, Projection};

use super::*;

impl Database {
    pub fn accounts(&self) -> Result<Vec<AccountRecord>, Error> {
        let conn = self.lock()?;
        crate::records::load_accounts(&conn)
    }

    pub fn account(&self, account_id: AccountId) -> Result<Option<AccountRecord>, Error> {
        let conn = self.lock()?;
        crate::records::load_account(&conn, account_id)
    }

    pub fn nodes(&self) -> Result<Vec<NodeRow>, Error> {
        let conn = self.lock()?;
        crate::records::load_nodes(&conn)
    }

    pub fn node(&self, node_id: NodeId) -> Result<Option<NodeRow>, Error> {
        let conn = self.lock()?;
        crate::records::load_node(&conn, node_id)
    }

    pub fn root_node(&self) -> Result<Option<NodeRow>, Error> {
        let conn = self.lock()?;
        crate::records::root_node(&conn)
    }

    pub fn children_of(&self, folder_id: NodeId) -> Result<Vec<NodeRow>, Error> {
        let conn = self.lock()?;
        crate::records::children_of(&conn, folder_id)
    }

    pub fn parts(&self, file_id: NodeId) -> Result<Vec<PartRecord>, Error> {
        let conn = self.lock()?;
        crate::records::load_parts(&conn, file_id)
    }

    pub fn stored_bytes_by_account(&self) -> Result<BTreeMap<AccountId, u64>, Error> {
        let conn = self.lock()?;
        crate::records::stored_bytes_by_account(&conn)
    }

    pub fn thumbnail_ref(&self, node_id: NodeId) -> Result<Option<String>, Error> {
        let conn = self.lock()?;
        Ok(crate::records::load_node(&conn, node_id)?.and_then(|row| row.thumb_ref))
    }

    pub fn projection(&self) -> Result<Projection, Error> {
        let conn = self.lock()?;
        Ok(Projection {
            vault_id: read_vault_id(&conn)?,
            local_revision: read_local_revision(&conn)?,
            storage_config: read_storage_config(&conn)?,
            pending_ops: read_pending_ops(&conn)?,
            accounts: crate::records::load_accounts(&conn)?,
            nodes: crate::records::load_nodes(&conn)?,
            parts: crate::records::load_all_parts(&conn)?,
        })
    }
}
