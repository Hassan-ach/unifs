use types::{AccountId, AccountRecord, NodeId, PartRecord};

use crate::error::Error;
use crate::model::{NodeRow, Projection};

use super::*;

impl Database {
    pub fn accounts(&self) -> Result<Vec<AccountRecord>, Error> {
        crate::records::load_accounts(&self.conn)
    }

    pub fn account(&self, account_id: AccountId) -> Result<Option<AccountRecord>, Error> {
        crate::records::load_account(&self.conn, account_id)
    }

    pub fn nodes(&self) -> Result<Vec<NodeRow>, Error> {
        crate::records::load_nodes(&self.conn)
    }

    pub fn node(&self, node_id: NodeId) -> Result<Option<NodeRow>, Error> {
        crate::records::load_node(&self.conn, node_id)
    }

    pub fn root_node(&self) -> Result<Option<NodeRow>, Error> {
        crate::records::root_node(&self.conn)
    }

    pub fn children_of(&self, folder_id: NodeId) -> Result<Vec<NodeRow>, Error> {
        crate::records::children_of(&self.conn, folder_id)
    }

    pub fn parts(&self, file_id: NodeId) -> Result<Vec<PartRecord>, Error> {
        crate::records::load_parts(&self.conn, file_id)
    }

    pub fn thumbnail_ref(&self, node_id: NodeId) -> Result<Option<String>, Error> {
        Ok(crate::records::load_node(&self.conn, node_id)?.and_then(|row| row.thumb_ref))
    }

    pub fn projection(&self) -> Result<Projection, Error> {
        Ok(Projection {
            vault_id: self.vault_id()?,
            local_revision: self.local_revision()?,
            storage_config: self.storage_config()?,
            pending_ops: self.pending_ops()?,
            accounts: self.accounts()?,
            nodes: self.nodes()?,
            parts: crate::records::load_all_parts(&self.conn)?,
        })
    }
}
