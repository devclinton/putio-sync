//! Transfer handler implementations

use crate::error::{ApiError, ApiResult};
use crate::models::transfers::{
    AddTransferRequest, CancelTransfersRequest, ClearRequest, ClearResponse, ClearedTransfer,
    ReaddResponse, RetryFailure, RetryManyResponse, StallInfo, TransferResponse,
};
use crate::models::{ListResponse, SuccessResponse};
use base64::Engine;
use putio_sync_client::RemoteId;
use putio_sync_client::{Feature, NewTransfer, Provider, PutioApiClient, ReaddError};
use putio_sync_core::stall::StallTracker;
use std::time::SystemTime;

/// A transfer for the API, with the tracker's stall verdict attached
fn with_stall(transfer: putio_sync_client::Transfer, tracker: &StallTracker) -> TransferResponse {
    let stall = tracker
        .get(transfer.id.clone())
        .map(|stall| StallInfo::new(&stall, SystemTime::now()));
    TransferResponse {
        stall,
        ..TransferResponse::from(transfer)
    }
}

/// List transfers from Put.io
///
/// # Arguments
///
/// * `client` - The shared Put.io client from `AppState`
/// * `tracker` - Stall verdicts from `AppState`
///
/// # Returns
///
/// List of active transfers
pub async fn list_transfers(
    client: &dyn Provider,
    tracker: &StallTracker,
    provider: Option<&str>,
) -> ApiResult<ListResponse<TransferResponse>> {
    // `?provider=`: that provider's transfers only, and only it is asked (071)
    let several = client.members().is_some();
    let asked = match provider {
        Some(name) => putio_sync_client::named(client, name).map_err(|e| match e {
            putio_sync_client::ClientError::Refused(message) => ApiError::BadRequest(message),
            e => e.into(),
        })?,
        None => client,
    };
    let transfers = asked.list_transfers().await?;

    // Convert to response models
    let transfer_responses: Vec<TransferResponse> = transfers
        .into_iter()
        .map(|transfer| {
            // With several providers each row says whose it is
            let holder = several
                .then(|| putio_sync_client::owner(client, &transfer.id).ok())
                .flatten()
                .map(|owner| owner.name().to_string());
            TransferResponse {
                provider: holder,
                ..with_stall(transfer, tracker)
            }
        })
        .collect();

    Ok(ListResponse::new(transfer_responses))
}

/// Add a new transfer
///
/// # Arguments
///
/// * `client` - The shared Put.io client from `AppState`
/// * `request` - Add transfer request with URL or file data
///
/// # Returns
///
/// Transfer information
pub async fn add_transfer(
    client: &dyn Provider,
    request: AddTransferRequest,
) -> ApiResult<TransferResponse> {
    // With several providers: the one named, else the one that holds the folder, else
    // the default (071). A name that is not in use is the caller's mistake.
    let client = putio_sync_client::choose(
        client,
        request.provider.as_deref(),
        Some(&request.parent_id),
    )
    .map_err(|e| match e {
        putio_sync_client::ClientError::Refused(message) => ApiError::BadRequest(message),
        e => e.into(),
    })?;
    // Asked before anything is sent or stored: a folder to save into, and a .torrent
    // file to upload, are features a provider may lack (feature 069)
    if request.parent_id != 0 {
        putio_sync_client::require(client, Feature::SaveIntoFolder)?;
    }
    if request.url.is_none() && request.file_data.is_some() {
        putio_sync_client::require(client, Feature::TorrentFile)?;
    }
    // Add transfer based on what's provided
    let transfer = if let Some(url) = request.url {
        // Add via URL (magnet link or torrent URL)
        client
            .add_transfer(NewTransfer::link(&url, Some(request.parent_id)))
            .await?
    } else if let Some(file_data) = request.file_data {
        // Decode base64 file data
        let file_bytes = base64::engine::general_purpose::STANDARD
            .decode(&file_data)
            .map_err(|e| ApiError::BadRequest(format!("Invalid base64 file data: {}", e)))?;

        // A provider that is not Put.io takes the bytes as they are
        let Some(putio) = client.as_putio() else {
            let transfer = client
                .add_transfer(NewTransfer::torrent("upload.torrent", file_bytes, None))
                .await?;
            return Ok(crate::models::transfers::TransferResponse::from(transfer));
        };

        // Write to temporary file
        let temp_dir = std::env::temp_dir();
        let temp_file_path = temp_dir.join(format!("upload_{}.torrent", uuid::Uuid::new_v4()));

        std::fs::write(&temp_file_path, file_bytes).map_err(|e| {
            tracing::warn!(error = %e, "Failed to write the uploaded torrent to a temporary file");
            ApiError::InternalError("Failed to store the uploaded file".to_string())
        })?;

        // Put.io takes the file as an upload
        let result = putio
            .add_transfer_file(
                &temp_file_path,
                Some(super::putio_id(&request.parent_id)?),
                None,
            )
            .await;

        // Clean up temporary file
        let _ = std::fs::remove_file(&temp_file_path);

        result?
    } else {
        return Err(ApiError::BadRequest(
            "Either url or file_data must be provided".to_string(),
        ));
    };

    Ok(crate::models::transfers::TransferResponse::from(transfer))
}

/// Get a single transfer by ID
///
/// # Arguments
///
/// * `client` - The shared Put.io client from `AppState`
/// * `tracker` - Stall verdicts from `AppState`
/// * `transfer_id` - Transfer ID to retrieve
///
/// # Returns
///
/// Transfer information
pub async fn get_transfer(
    client: &dyn Provider,
    tracker: &StallTracker,
    transfer_id: impl Into<RemoteId>,
) -> ApiResult<TransferResponse> {
    let transfer_id: RemoteId = transfer_id.into();
    // Get transfer
    let transfer = client.transfer(transfer_id).await?;

    Ok(with_stall(transfer, tracker))
}

/// Cancel a transfer and add its magnet again to the same folder (feature 007)
///
/// Put.io refuses a second transfer for a torrent it already has, so the cancel comes
/// first. If the add then fails the error says the old transfer is gone and carries the
/// magnet in `details`, so the operator can add it by hand.
///
/// # Arguments
///
/// * `client` - The shared Put.io client from `AppState`
/// * `transfer_id` - Transfer ID to re-add
///
/// # Returns
///
/// The cancelled ID and the new transfer
pub async fn readd_transfer(client: &PutioApiClient, transfer_id: i64) -> ApiResult<ReaddResponse> {
    match client.readd_transfer(transfer_id).await {
        Ok(readded) => Ok(ReaddResponse {
            cancelled_id: readded.cancelled_id,
            transfer: TransferResponse::from(readded.transfer),
        }),
        Err(ReaddError::NoMagnet(_)) => Err(ApiError::BadRequest(format!(
            "Transfer {} has no magnet link to re-add",
            transfer_id
        ))),
        Err(ReaddError::Client(e)) => Err(e.into()),
        Err(ReaddError::AddFailed {
            cancelled_id,
            name,
            magnet,
            source,
        }) => Err(ApiError::Internal(format!(
            "Cancelled transfer {} ({}) but couldn't add it again: {}",
            cancelled_id, name, source
        ))
        .with_details(magnet)),
    }
}

/// Cancel transfers
///
/// # Arguments
///
/// * `client` - The shared Put.io client from `AppState`
/// * `request` - Cancel transfers request with transfer IDs
///
/// # Returns
///
/// Success response
pub async fn cancel_transfers(
    client: &dyn Provider,
    request: CancelTransfersRequest,
) -> ApiResult<SuccessResponse> {
    // Cancel transfers
    let ids = request.transfer_ids.to_vec();
    client.cancel_transfers(ids).await?;

    Ok(SuccessResponse {
        message: format!(
            "Successfully cancelled {} transfer(s)",
            request.transfer_ids.len()
        ),
    })
}

/// Remove a single transfer
///
/// # Arguments
///
/// * `client` - The shared Put.io client from `AppState`
/// * `transfer_id` - Transfer ID to remove
///
/// # Returns
///
/// Success response
pub async fn remove_transfer(
    client: &dyn Provider,
    transfer_id: impl Into<RemoteId>,
) -> ApiResult<SuccessResponse> {
    let transfer_id: RemoteId = transfer_id.into();
    // Use cancel_transfers with a single transfer ID
    let request = CancelTransfersRequest {
        transfer_ids: vec![transfer_id],
    };
    cancel_transfers(client, request).await
}

/// Remove several transfers with one Put.io cancel (feature 008)
///
/// # Arguments
///
/// * `client` - The shared Put.io client from `AppState`
/// * `transfer_ids` - Transfers to remove, already deduplicated
///
/// # Returns
///
/// Success response with the count
pub async fn remove_transfers(
    client: &dyn Provider,
    transfer_ids: Vec<RemoteId>,
) -> ApiResult<SuccessResponse> {
    let count = transfer_ids.len();
    let ids = transfer_ids.into_iter().collect();
    client.cancel_transfers(ids).await?;
    tracing::info!(count, "Removed transfers");
    Ok(SuccessResponse {
        message: format!("Removed {} transfer(s)", count),
    })
}

/// Retry several transfers, one call each (Put.io has no multi-id retry); a refusal is
/// reported for that id and the rest still run (feature 008). Each id goes to its own
/// provider: Put.io's restart, another provider's [`Provider::retry`] (feature 071).
///
/// # Arguments
///
/// * `client` - The shared client from `AppState`
/// * `transfer_ids` - Transfers to retry, already deduplicated
///
/// # Returns
///
/// The ids their provider accepted and those it refused, with why
pub async fn retry_transfers(
    client: &dyn Provider,
    transfer_ids: Vec<RemoteId>,
) -> ApiResult<RetryManyResponse> {
    let mut response = RetryManyResponse::default();
    for id in transfer_ids {
        match retry_one(client, &id).await {
            Ok(()) => response.retried.push(id),
            Err(e) => response.failed.push(RetryFailure {
                id,
                error: e.to_string(),
            }),
        }
    }
    tracing::info!(
        retried = response.retried.len(),
        failed = response.failed.len(),
        "Retried transfers"
    );
    Ok(response)
}

/// Retry one transfer with the provider that holds it
async fn retry_one(client: &dyn Provider, id: &RemoteId) -> putio_sync_client::ClientResult<()> {
    let owner = putio_sync_client::owner(client, id)?;
    match owner.as_putio() {
        Some(putio) => putio.retry_transfer(id.putio()?).await,
        None => owner.retry(id.clone()).await.map(|_| ()),
    }
}

/// Clear the transfers in a status group from the Put.io transfer list (feature 008)
///
/// Lists the transfers, keeps those in the group, then (unless `dry_run`) cleans them with
/// one call and cancels any the clean left in place with one more (research R3).
///
/// # Arguments
///
/// * `client` - The shared Put.io client from `AppState`
/// * `request` - Status group and `dry_run`
///
/// # Returns
///
/// The transfers cleared (or that would be)
pub async fn clear_transfers(
    client: &PutioApiClient,
    request: ClearRequest,
) -> ApiResult<ClearResponse> {
    let matching: Vec<ClearedTransfer> = client
        .list_transfers()
        .await?
        .transfers
        .into_iter()
        .filter(|t| request.status.matches(&t.status))
        .map(|t| ClearedTransfer {
            id: t.id,
            name: t.name,
            status: t.status,
        })
        .collect();

    if !request.dry_run && !matching.is_empty() {
        // Put.io's own listing: every id is a number
        let ids: Vec<i64> = matching.iter().filter_map(|t| t.id.number()).collect();
        let cleaned = client.clean_transfers(ids.clone()).await?;
        let left: Vec<i64> = ids.into_iter().filter(|id| !cleaned.contains(id)).collect();
        let cancelled = left.len();
        if !left.is_empty() {
            client.cancel_transfers(left).await?;
        }
        tracing::info!(
            group = ?request.status,
            count = matching.len(),
            cancelled,
            "Cleared transfers"
        );
    }

    Ok(ClearResponse {
        status: request.status,
        dry_run: request.dry_run,
        count: matching.len(),
        transfers: matching,
    })
}

/// Retry a failed transfer
///
/// # Arguments
///
/// * `client` - The shared Put.io client from `AppState`
/// * `transfer_id` - Transfer ID to retry
///
/// # Returns
///
/// Transfer information
pub async fn retry_transfer(
    client: &PutioApiClient,
    transfer_id: i64,
) -> ApiResult<crate::models::transfers::TransferResponse> {
    // Retry transfer
    client.retry_transfer(transfer_id).await?;

    // Get the transfer after retrying
    let transfer_response = client.get_transfer_info(transfer_id).await?;

    Ok(crate::models::transfers::TransferResponse::from(
        transfer_response.transfer,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_add_transfer_request_construction() {
        let request = AddTransferRequest {
            url: Some("magnet:?xt=urn:btih:test".to_string()),
            file_data: None,
            parent_id: 123.into(),
            choice: None,
            choose_first: false,
            provider: None,
        };

        assert_eq!(request.url, Some("magnet:?xt=urn:btih:test".to_string()));
        assert_eq!(request.parent_id, 123);
    }

    #[test]
    fn test_cancel_transfers_request_construction() {
        let request = CancelTransfersRequest {
            transfer_ids: vec![1.into(), 2.into(), 3.into()],
        };

        assert_eq!(request.transfer_ids.len(), 3);
    }
}
