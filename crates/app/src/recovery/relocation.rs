use storage::OperationId;

use crate::error::AppError;
use crate::state::CoreState;

pub(crate) fn relocation_committed(
    state: &CoreState,
    operation_id: OperationId,
    journal: &storage::RelocationJournal,
) -> Result<bool, AppError> {
    let referenced =
        state.db.projection()?.parts.iter().map(|part| part.cloud_object_name).collect::<Vec<_>>();
    Ok(journal.segments.iter().enumerate().any(|(index, _)| {
        crate::migration::object_name(operation_id, u32::try_from(index).unwrap_or(u32::MAX))
            .map(|name| referenced.contains(&name))
            .unwrap_or(false)
    }))
}

pub(super) async fn recover_relocation(
    state: &mut CoreState,
    operation_id: OperationId,
    record: &storage::JournalRecord,
) -> Result<(), AppError> {
    let storage::JournalRecord::Relocation(journal) = record else {
        return Ok(());
    };
    let committed = relocation_committed(state, operation_id, journal)?;
    if !committed
        && matches!(
            journal.state,
            storage::RelocationState::Planned
                | storage::RelocationState::Reserved
                | storage::RelocationState::Copied
                | storage::RelocationState::Verified
        )
    {
        let mut failure = None;
        for (index, segment) in journal.segments.iter().enumerate() {
            let name = crate::migration::object_name(
                operation_id,
                u32::try_from(index).map_err(|_| AppError::InvalidErrorCode)?,
            )?;
            let provider = state.provider(segment.account_id)?;
            let location = provider.ensure_location(provider_api::LocationKind::Data).await?;
            let object = provider_api::ObjectName::from_bytes(name.to_lower_hex().as_bytes())
                .map_err(AppError::Provider)?;
            for object in provider.find_by_name(&location, &object).await? {
                if let Err(error) = provider
                    .delete_object(
                        &types::ProviderObjectId::parse_bytes(&object.provider_object_id)
                            .map_err(AppError::Types)?,
                    )
                    .await
                {
                    failure = Some(AppError::Provider(error));
                }
            }
        }
        if let Some(error) = failure {
            return Err(error);
        }
    }
    let request = types::RequestId::from_uuid(uuid::Uuid::from_bytes(*operation_id.as_bytes()));
    state.db.release_transaction(request)?;
    if let Some(entry) = state.db.journal_entry(request)? {
        if entry.state == db::JournalState::Pending {
            state.db.mark_journal_applied(request, entry.updated_at)?;
        }
    }
    Ok(())
}
