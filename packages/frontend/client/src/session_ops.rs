//! Authoritative document-lifecycle mutations on [`WorkspaceSession`] (rename, trash, restore,
//! journal binding, and pending WAL persistence queueing).

use std::collections::BTreeMap;

use affine_store::{
    sync::PushDocIntent,
    workspace_db::{DocPropertiesRow, FolderRow, PendingDocUpdate, WorkspaceDbTableName},
};
use blocksuite_editor::EditorDocId;
use blocksuite_playground_doc::read::BlockContent;

use crate::{ClientError, ClientResult, session::WorkspaceSession};

impl WorkspaceSession {
    /// Rename `doc_id` authoritatively in both `WorkspaceRootDoc` (`meta.pages`) and its open
    /// `PageDocSession` (`affine:page` `prop:title`), queuing root and page CRDT updates for
    /// `SpaceSyncEngine` and SQLite WAL persistence.
    pub fn rename_document(
        &mut self,
        doc_id: &str,
        new_title: &str,
        now_ms: i64,
    ) -> ClientResult<bool> {
        let mut changed = false;
        let root_update = {
            let mut dir = self.directory.lock_directory();
            dir.db_mut()
                .rename_page(doc_id, new_title)
                .map_err(|e| ClientError::Store(e.to_string()))?
        };
        if let Some(bytes) = root_update {
            self.sync.push_doc_update(
                self.space_id.clone(),
                bytes,
                PushDocIntent::Update,
                now_ms,
            )?;
            changed = true;
        }
        if let Some(page) = self.open_docs.get_mut(doc_id) {
            let snap = page
                .read_page_snapshot()
                .map_err(|e| ClientError::Store(e.to_string()))?;
            if let Some(root) = &snap.root
                && let BlockContent::Page { title } = &root.content
                && title.plain != new_title
            {
                let before_sv = page
                    .encode_state_vector_v1()
                    .map_err(|e| ClientError::Store(e.to_string()))?;
                let before_state = page
                    .encode_update_v1()
                    .map_err(|e| ClientError::Store(e.to_string()))?;
                let ts = now_ms.max(0) as u64;
                let old_len = title.plain.encode_utf16().count() as u64;
                if old_len > 0 {
                    page.remove_text(&root.id, "prop:title", 0, old_len, ts)
                        .map_err(|e| ClientError::Store(e.to_string()))?;
                }
                if !new_title.is_empty() {
                    page.insert_text(&root.id, "prop:title", 0, new_title, ts)
                        .map_err(|e| ClientError::Store(e.to_string()))?;
                }
                let after_state = page
                    .encode_update_v1()
                    .map_err(|e| ClientError::Store(e.to_string()))?;
                if before_state != after_state {
                    let encoded_diff = page
                        .encode_diff_v1(&before_sv)
                        .map_err(|e| ClientError::Store(e.to_string()))?;
                    let diff = if !encoded_diff.is_empty() && encoded_diff.as_slice() != [0, 0] {
                        encoded_diff
                    } else {
                        after_state
                    };
                    let updated_snap = page
                        .read_page_snapshot()
                        .map_err(|e| ClientError::Store(e.to_string()))?;
                    self.directory.upsert_doc_snapshot(
                        &EditorDocId::new(doc_id),
                        std::sync::Arc::new(updated_snap),
                        page.revision(),
                    );
                    self.sync.push_doc_update(
                        doc_id,
                        diff.clone(),
                        PushDocIntent::Update,
                        now_ms,
                    )?;
                    self.pending_persist_updates.push(PendingDocUpdate {
                        doc_id: doc_id.to_string(),
                        update: diff,
                    });
                    changed = true;
                }
            }
        }
        Ok(changed)
    }

    /// Soft-delete (trash) `doc_id` in `WorkspaceRootDoc` and queue the root update for sync/WAL.
    pub fn trash_document(&mut self, doc_id: &str, now_ms: i64) -> ClientResult<bool> {
        let root_update = {
            let mut dir = self.directory.lock_directory();
            dir.db_mut()
                .trash_page(doc_id, now_ms)
                .map_err(|e| ClientError::Store(e.to_string()))?
        };
        if let Some(bytes) = root_update {
            self.sync.push_doc_update(
                self.space_id.clone(),
                bytes,
                PushDocIntent::Update,
                now_ms,
            )?;
            return Ok(true);
        }
        Ok(false)
    }

    /// Restore a trashed `doc_id` in `WorkspaceRootDoc` and queue the root update for sync/WAL.
    pub fn restore_document(&mut self, doc_id: &str, now_ms: i64) -> ClientResult<bool> {
        let root_update = {
            let mut dir = self.directory.lock_directory();
            dir.db_mut()
                .restore_page(doc_id)
                .map_err(|e| ClientError::Store(e.to_string()))?
        };
        if let Some(bytes) = root_update {
            self.sync.push_doc_update(
                self.space_id.clone(),
                bytes,
                PushDocIntent::Update,
                now_ms,
            )?;
            return Ok(true);
        }
        Ok(false)
    }

    /// Permanently delete `doc_id` from `WorkspaceRootDoc` (`meta.pages` and `spaces`), evict any
    /// in-memory open page session, issue `space:delete-doc` when connected, and queue `doc_id`
    /// for SQLite WAL row deletion (`updates`, `snapshots`, `clocks`, `indexer_sync`).
    pub fn delete_document_permanently(&mut self, doc_id: &str, now_ms: i64) -> ClientResult<bool> {
        let root_update = {
            let mut dir = self.directory.lock_directory();
            dir.db_mut()
                .delete_page(doc_id)
                .map_err(|e| ClientError::Store(e.to_string()))?
        };
        self.open_docs.remove(doc_id);
        self.pending_remote_loads.remove(doc_id);
        if self.active_doc_id.as_deref() == Some(doc_id) {
            self.active_doc_id = None;
        }
        self.pending_persist_updates.retain(|u| u.doc_id != doc_id);
        if !self.pending_deleted_docs.iter().any(|d| d == doc_id) {
            self.pending_deleted_docs.push(doc_id.to_string());
        }
        if self.sync.state() == affine_store::sync::SpaceSyncState::Ready {
            let _ = self.sync.delete_doc(doc_id, now_ms);
        }
        if let Some(bytes) = root_update {
            self.sync.push_doc_update(
                self.space_id.clone(),
                bytes,
                PushDocIntent::Update,
                now_ms,
            )?;
            return Ok(true);
        }
        Ok(false)
    }

    /// Seed an empty in-memory [`blocksuite_playground_doc::session::PageDocSession`] for an
    /// uncached cloud document and issue (or queue) a `space:load-doc` pull on `SpaceSyncEngine`.
    pub fn request_remote_doc_load(
        &mut self,
        doc_id: &str,
        now_ms: i64,
    ) -> ClientResult<&blocksuite_playground_doc::session::PageDocSession> {
        if !self.open_docs.contains_key(doc_id) {
            let page =
                blocksuite_playground_doc::session::PageDocSession::new(doc_id, self.client_id())
                    .map_err(|e| ClientError::Store(e.to_string()))?;
            self.open_docs.insert(doc_id.to_string(), page);
        }
        if self.sync.state() == affine_store::sync::SpaceSyncState::Ready {
            let _ = self.sync.load_doc(doc_id, None, now_ms)?;
        } else {
            self.pending_remote_loads.insert(doc_id.to_string());
        }
        self.open_document(doc_id)
    }

    /// Drain document IDs permanently deleted since the last SQLite flush.
    pub fn drain_pending_deleted_docs(&mut self) -> Vec<String> {
        std::mem::take(&mut self.pending_deleted_docs)
    }

    /// Bind `doc_id` to a journal `date` in `db$docProperties` while preserving any existing
    /// properties on that row, and queue the table update for `SpaceSyncEngine` and SQLite WAL.
    pub fn set_doc_journal_date(
        &mut self,
        doc_id: &str,
        date: &str,
        now_ms: i64,
    ) -> ClientResult<()> {
        let diff = {
            let mut dir = self.directory.lock_directory();
            let existing = match dir.db().db_table(WorkspaceDbTableName::DocProperties) {
                Some(table) => table
                    .get_row::<DocPropertiesRow>(doc_id)
                    .map_err(|e| ClientError::Store(e.to_string()))?,
                None => None,
            };
            let mut row = existing.unwrap_or_else(|| DocPropertiesRow {
                id: doc_id.to_string(),
                primary_mode: Some("page".to_string()),
                edgeless_color_theme: None,
                journal: None,
                page_width: None,
                is_template: None,
                integration_type: None,
                created_by: None,
                updated_by: None,
                custom_fields: BTreeMap::new(),
            });
            row.journal = Some(date.to_string());
            dir.db_mut()
                .upsert_db_row(WorkspaceDbTableName::DocProperties, &row)
                .map_err(|e| ClientError::Store(e.to_string()))?
        };
        if !diff.is_empty() && diff.as_slice() != [0, 0] {
            self.sync.push_doc_update(
                WorkspaceDbTableName::DocProperties.local_doc_id(),
                diff,
                PushDocIntent::Update,
                now_ms,
            )?;
        }
        Ok(())
    }

    /// Upsert a folder placement row in `db$folders` and queue the table update for
    /// `SpaceSyncEngine` and SQLite WAL persistence.
    pub fn upsert_folder_row(&mut self, row: &FolderRow, now_ms: i64) -> ClientResult<()> {
        let diff = {
            let mut dir = self.directory.lock_directory();
            dir.db_mut()
                .upsert_db_row(WorkspaceDbTableName::Folders, row)
                .map_err(|e| ClientError::Store(e.to_string()))?
        };
        if !diff.is_empty() && diff.as_slice() != [0, 0] {
            self.sync.push_doc_update(
                WorkspaceDbTableName::Folders.local_doc_id(),
                diff,
                PushDocIntent::Update,
                now_ms,
            )?;
        }
        Ok(())
    }

    /// Enqueue externally returned `PendingDocUpdate`s so a subsequent `drain_pending_persist_updates`
    /// persists them atomically to SQLite WAL.
    pub fn enqueue_pending_persist_updates(&mut self, mut updates: Vec<PendingDocUpdate>) {
        self.pending_persist_updates.append(&mut updates);
    }
}
