//! The cloud provider interface (feature 069, step 1)
//!
//! What the rest of the workspace needs from a cloud account, whoever runs it: add a
//! transfer, list transfers and files, get a download link, delete, and read the account
//! and its space. [`PutioApiClient`] is the first and only implementation.
//!
//! The trait is object safe, so one `Arc<dyn Provider>` can sit in app state and be
//! swapped for another provider, or be one of several. Callers that need something only
//! Put.io has (subtitles, MP4 conversion, moving and renaming, the OAuth sign-in) get the
//! concrete client back through [`Provider::as_putio`] or [`require_putio`]; each of
//! those is work a later provider has to face. `specs/069-cloud-providers` lists them.

use crate::client::PutioApiClient;
use crate::error::{ClientError, ClientResult};
use crate::models::{AccountInfo, FileEntry, FilesListResponse, Transfer};
use futures_util::future::BoxFuture;
use std::fmt;
use std::sync::Arc;

/// The id a provider gives a file, folder or transfer
///
/// A number today, because Put.io's ids are numbers and the database stores them as such.
/// Callers pass it on without looking inside, so a provider with text ids changes this
/// type and not every signature.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RemoteId(i64);

impl RemoteId {
    /// The number behind the id, for the database and for Put.io's own calls
    pub fn as_i64(self) -> i64 {
        self.0
    }
}

impl From<i64> for RemoteId {
    fn from(id: i64) -> Self {
        Self(id)
    }
}

impl From<RemoteId> for i64 {
    fn from(id: RemoteId) -> Self {
        id.0
    }
}

impl fmt::Display for RemoteId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// What a provider can do beyond the core operations
///
/// `Default` is a provider that can do none of it. Nothing is switched on or off by
/// these flags yet: with one provider there is nothing to gate. They are here so each
/// later provider says what it lacks in one place.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Capabilities {
    /// Files live in folders that can be listed, made and deleted
    pub folders: bool,
    /// Files and folders can be moved and renamed
    pub move_rename: bool,
    /// A transfer can be told which folder to save into
    pub save_into_folder: bool,
    /// The provider finds subtitles for a video
    pub subtitle_lookup: bool,
    /// The provider converts a video to MP4
    pub mp4_conversion: bool,
    /// Files can be searched by name
    pub search: bool,
    /// A failed transfer can be retried in place
    pub retry_transfer: bool,
    /// Finished transfers can be cleared from the list without deleting their files
    pub clean_transfers: bool,
    /// The provider calls a URL when a transfer finishes
    pub transfer_callback: bool,
    /// A file can be uploaded to the account
    pub upload: bool,
    /// A download link is fetched with the account's credentials on the request
    pub authenticated_downloads: bool,
    /// A download link stays good for as long as the file does and costs no call to
    /// make, so it can be kept with a queued file and used again on a retry. Without
    /// this, a link is asked for when a download starts and again on each retry.
    pub lasting_links: bool,
}

impl Capabilities {
    /// Everything Put.io does
    pub const PUTIO: Self = Self {
        folders: true,
        move_rename: true,
        save_into_folder: true,
        subtitle_lookup: true,
        mp4_conversion: true,
        search: true,
        retry_transfer: true,
        clean_transfers: true,
        transfer_callback: true,
        upload: true,
        authenticated_downloads: true,
        lasting_links: true,
    };
}

/// Where a new transfer comes from
#[derive(Debug, Clone)]
pub enum TransferSource<'a> {
    /// A magnet link or an http(s) URL
    Link(&'a str),
    /// The bytes of a `.torrent` file and the name to give it
    Torrent { filename: &'a str, bytes: Vec<u8> },
}

/// A transfer to add
#[derive(Debug, Clone)]
pub struct NewTransfer<'a> {
    pub source: TransferSource<'a>,
    /// Folder to save into; `None` is the account's default
    pub parent: Option<RemoteId>,
    /// URL the provider calls when the transfer finishes, where it can
    /// ([`Capabilities::transfer_callback`]); only used with [`TransferSource::Link`]
    pub callback_url: Option<String>,
}

impl<'a> NewTransfer<'a> {
    /// A magnet link or URL, saved into `parent`
    pub fn link(url: &'a str, parent: Option<RemoteId>) -> Self {
        Self {
            source: TransferSource::Link(url),
            parent,
            callback_url: None,
        }
    }

    /// A `.torrent` file's bytes, saved into `parent`
    pub fn torrent(filename: &'a str, bytes: Vec<u8>, parent: Option<RemoteId>) -> Self {
        Self {
            source: TransferSource::Torrent { filename, bytes },
            parent,
            callback_url: None,
        }
    }
}

/// A cloud account that fetches torrents and links and serves the files back
pub trait Provider: Send + Sync + 'static {
    /// Short stable name, `"putio"`
    fn name(&self) -> &'static str;

    /// What this provider can do beyond the methods below
    fn capabilities(&self) -> Capabilities;

    /// The account and its space
    fn account(&self) -> BoxFuture<'_, ClientResult<AccountInfo>>;

    /// Add a transfer
    fn add_transfer<'a>(&'a self, new: NewTransfer<'a>) -> BoxFuture<'a, ClientResult<Transfer>>;

    /// Every transfer and its state
    fn list_transfers(&self) -> BoxFuture<'_, ClientResult<Vec<Transfer>>>;

    /// One transfer
    fn transfer(&self, id: RemoteId) -> BoxFuture<'_, ClientResult<Transfer>>;

    /// Cancel transfers, or remove finished ones from the list
    fn cancel_transfers(&self, ids: Vec<RemoteId>) -> BoxFuture<'_, ClientResult<()>>;

    /// The files and folders in a folder, and the folder itself
    fn list_files(&self, parent: RemoteId) -> BoxFuture<'_, ClientResult<FilesListResponse>>;

    /// One file or folder
    fn file(&self, id: RemoteId) -> BoxFuture<'_, ClientResult<FileEntry>>;

    /// A link the file can be downloaded from, with [`Self::download_request`]
    fn download_link(&self, id: RemoteId) -> BoxFuture<'_, ClientResult<String>>;

    /// A GET for a link from [`Self::download_link`], carrying whatever the provider
    /// needs to serve it, built on [`Self::download_client`]
    fn download_request(&self, link: &str) -> ClientResult<reqwest::RequestBuilder>;

    /// The HTTP client downloads run on: timeouts for a connection gone silent, none for
    /// a long transfer
    fn download_client(&self) -> &reqwest::Client;

    /// Delete files and folders
    fn delete_files(&self, ids: Vec<RemoteId>) -> BoxFuture<'_, ClientResult<()>>;

    /// The Put.io client, when this is Put.io: the way to what only Put.io has
    fn as_putio(&self) -> Option<&PutioApiClient> {
        None
    }
}

/// The Put.io client behind `provider`, or an error for a feature only Put.io has
pub fn require_putio(provider: &dyn Provider) -> ClientResult<&PutioApiClient> {
    provider.as_putio().ok_or_else(|| {
        ClientError::InternalError(format!(
            "{} cannot do this; it needs Put.io",
            provider.name()
        ))
    })
}

/// The link to keep with a queued file: the provider's when its links last
/// ([`Capabilities::lasting_links`]), and none (an empty string) when they do not. A
/// link that expires is asked for when the download starts, so asking at queue time
/// would spend a call per file on a link nobody uses.
pub async fn link_to_keep(provider: &dyn Provider, id: RemoteId) -> ClientResult<String> {
    if provider.capabilities().lasting_links {
        provider.download_link(id).await
    } else {
        Ok(String::new())
    }
}

fn numbers(ids: Vec<RemoteId>) -> Vec<i64> {
    ids.into_iter().map(RemoteId::as_i64).collect()
}

impl Provider for PutioApiClient {
    fn name(&self) -> &'static str {
        "putio"
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities::PUTIO
    }

    fn account(&self) -> BoxFuture<'_, ClientResult<AccountInfo>> {
        Box::pin(self.get_account_info())
    }

    fn add_transfer<'a>(&'a self, new: NewTransfer<'a>) -> BoxFuture<'a, ClientResult<Transfer>> {
        Box::pin(async move {
            let parent = new.parent.map(RemoteId::as_i64);
            match new.source {
                TransferSource::Link(url) => {
                    self.add_transfer_url(url, parent, new.callback_url).await
                }
                TransferSource::Torrent { filename, bytes } => {
                    self.add_transfer_torrent(filename, bytes, parent).await
                }
            }
        })
    }

    fn list_transfers(&self) -> BoxFuture<'_, ClientResult<Vec<Transfer>>> {
        Box::pin(async move { Ok(PutioApiClient::list_transfers(self).await?.transfers) })
    }

    fn transfer(&self, id: RemoteId) -> BoxFuture<'_, ClientResult<Transfer>> {
        Box::pin(async move { Ok(self.get_transfer_info(id.as_i64()).await?.transfer) })
    }

    fn cancel_transfers(&self, ids: Vec<RemoteId>) -> BoxFuture<'_, ClientResult<()>> {
        Box::pin(PutioApiClient::cancel_transfers(self, numbers(ids)))
    }

    fn list_files(&self, parent: RemoteId) -> BoxFuture<'_, ClientResult<FilesListResponse>> {
        Box::pin(PutioApiClient::list_files(self, parent.as_i64()))
    }

    fn file(&self, id: RemoteId) -> BoxFuture<'_, ClientResult<FileEntry>> {
        Box::pin(async move { Ok(self.get_file_details(id.as_i64()).await?.file) })
    }

    fn download_link(&self, id: RemoteId) -> BoxFuture<'_, ClientResult<String>> {
        let link = self.get_download_url(id.as_i64());
        Box::pin(async move { Ok(link) })
    }

    fn download_request(&self, link: &str) -> ClientResult<reqwest::RequestBuilder> {
        self.authenticated_download_request(link)
    }

    fn download_client(&self) -> &reqwest::Client {
        PutioApiClient::download_client(self)
    }

    fn delete_files(&self, ids: Vec<RemoteId>) -> BoxFuture<'_, ClientResult<()>> {
        Box::pin(PutioApiClient::delete_files(self, numbers(ids)))
    }

    fn as_putio(&self) -> Option<&PutioApiClient> {
        Some(self)
    }
}

/// A shared provider is a provider, so `&Arc<PutioApiClient>` passes as `&dyn Provider`
impl<P: Provider + ?Sized> Provider for Arc<P> {
    fn name(&self) -> &'static str {
        (**self).name()
    }

    fn capabilities(&self) -> Capabilities {
        (**self).capabilities()
    }

    fn account(&self) -> BoxFuture<'_, ClientResult<AccountInfo>> {
        (**self).account()
    }

    fn add_transfer<'a>(&'a self, new: NewTransfer<'a>) -> BoxFuture<'a, ClientResult<Transfer>> {
        (**self).add_transfer(new)
    }

    fn list_transfers(&self) -> BoxFuture<'_, ClientResult<Vec<Transfer>>> {
        (**self).list_transfers()
    }

    fn transfer(&self, id: RemoteId) -> BoxFuture<'_, ClientResult<Transfer>> {
        (**self).transfer(id)
    }

    fn cancel_transfers(&self, ids: Vec<RemoteId>) -> BoxFuture<'_, ClientResult<()>> {
        (**self).cancel_transfers(ids)
    }

    fn list_files(&self, parent: RemoteId) -> BoxFuture<'_, ClientResult<FilesListResponse>> {
        (**self).list_files(parent)
    }

    fn file(&self, id: RemoteId) -> BoxFuture<'_, ClientResult<FileEntry>> {
        (**self).file(id)
    }

    fn download_link(&self, id: RemoteId) -> BoxFuture<'_, ClientResult<String>> {
        (**self).download_link(id)
    }

    fn download_request(&self, link: &str) -> ClientResult<reqwest::RequestBuilder> {
        (**self).download_request(link)
    }

    fn download_client(&self) -> &reqwest::Client {
        (**self).download_client()
    }

    fn delete_files(&self, ids: Vec<RemoteId>) -> BoxFuture<'_, ClientResult<()>> {
        (**self).delete_files(ids)
    }

    fn as_putio(&self) -> Option<&PutioApiClient> {
        (**self).as_putio()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mockito::Server;

    /// A provider that is not Put.io and can do nothing
    struct Bare(reqwest::Client);

    impl Provider for Bare {
        fn name(&self) -> &'static str {
            "bare"
        }
        fn capabilities(&self) -> Capabilities {
            Capabilities::default()
        }
        fn account(&self) -> BoxFuture<'_, ClientResult<AccountInfo>> {
            Box::pin(async { Err(ClientError::ApiError("no account".into())) })
        }
        fn add_transfer<'a>(&'a self, _: NewTransfer<'a>) -> BoxFuture<'a, ClientResult<Transfer>> {
            Box::pin(async { Err(ClientError::ApiError("no transfers".into())) })
        }
        fn list_transfers(&self) -> BoxFuture<'_, ClientResult<Vec<Transfer>>> {
            Box::pin(async { Ok(Vec::new()) })
        }
        fn transfer(&self, _: RemoteId) -> BoxFuture<'_, ClientResult<Transfer>> {
            Box::pin(async { Err(ClientError::ApiError("no transfers".into())) })
        }
        fn cancel_transfers(&self, _: Vec<RemoteId>) -> BoxFuture<'_, ClientResult<()>> {
            Box::pin(async { Ok(()) })
        }
        fn list_files(&self, _: RemoteId) -> BoxFuture<'_, ClientResult<FilesListResponse>> {
            Box::pin(async { Err(ClientError::ApiError("no files".into())) })
        }
        fn file(&self, _: RemoteId) -> BoxFuture<'_, ClientResult<FileEntry>> {
            Box::pin(async { Err(ClientError::ApiError("no files".into())) })
        }
        fn download_link(&self, id: RemoteId) -> BoxFuture<'_, ClientResult<String>> {
            Box::pin(async move { Ok(format!("http://bare.invalid/{id}")) })
        }
        fn download_request(&self, link: &str) -> ClientResult<reqwest::RequestBuilder> {
            Ok(self.0.get(link))
        }
        fn download_client(&self) -> &reqwest::Client {
            &self.0
        }
        fn delete_files(&self, _: Vec<RemoteId>) -> BoxFuture<'_, ClientResult<()>> {
            Box::pin(async { Ok(()) })
        }
    }

    #[test]
    fn putio_says_it_can_do_everything_and_a_bare_provider_nothing() {
        let putio = PutioApiClient::new("t".to_string());
        assert_eq!(putio.name(), "putio");
        assert_eq!(putio.capabilities(), Capabilities::PUTIO);
        let none = Capabilities::default();
        assert!(!none.folders && !none.subtitle_lookup && !none.mp4_conversion);
        assert_ne!(none, Capabilities::PUTIO);
    }

    #[tokio::test]
    async fn a_link_is_kept_with_a_queued_file_only_where_links_last() {
        let putio = PutioApiClient::new("t".to_string());
        assert!(putio.capabilities().lasting_links);
        let kept = link_to_keep(&putio, 3.into()).await.unwrap();
        assert_eq!(kept, putio.get_download_url(3));

        let bare = Bare(reqwest::Client::new());
        assert!(!bare.capabilities().lasting_links);
        assert_eq!(link_to_keep(&bare, 3.into()).await.unwrap(), "");
    }

    #[test]
    fn the_way_to_putio_is_open_only_for_putio() {
        let putio: Arc<dyn Provider> = Arc::new(PutioApiClient::new("t".to_string()));
        assert!(putio.as_putio().is_some());
        assert!(require_putio(putio.as_ref()).is_ok());
        // Through the shared handle too
        assert!(require_putio(&putio).is_ok());

        let bare: Arc<dyn Provider> = Arc::new(Bare(reqwest::Client::new()));
        assert!(bare.as_putio().is_none());
        let error = require_putio(bare.as_ref()).err().expect("not Put.io");
        assert!(error.to_string().contains("bare"), "{error}");
    }

    #[test]
    fn an_id_goes_in_and_comes_out_the_same() {
        let id = RemoteId::from(42);
        assert_eq!(id.as_i64(), 42);
        assert_eq!(i64::from(id), 42);
        assert_eq!(id.to_string(), "42");
    }

    #[tokio::test]
    async fn the_interface_makes_the_calls_the_client_makes() {
        let mut server = Server::new_async().await;
        let transfer = r#"{"id":7,"name":"a","status":"COMPLETED","created_at":"2026-01-01T00:00:00",
            "save_parent_id":0,"file_id":3}"#;
        let file = r#"{"id":3,"name":"a.mkv","size":5,"file_type":"VIDEO","parent_id":0}"#;
        let list = server
            .mock("GET", "/transfers/list")
            .with_body(format!(r#"{{"status":"OK","transfers":[{transfer}]}}"#))
            .create_async()
            .await;
        let one = server
            .mock("GET", "/transfers/7")
            .with_body(format!(r#"{{"status":"OK","transfer":{transfer}}}"#))
            .create_async()
            .await;
        let details = server
            .mock("GET", "/files/3")
            .with_body(format!(r#"{{"status":"OK","file":{file}}}"#))
            .create_async()
            .await;
        let add = server
            .mock("POST", "/transfers/add")
            .match_body(mockito::Matcher::PartialJsonString(
                r#"{"url":"magnet:?xt=urn:btih:abc","save_parent_id":9}"#.to_string(),
            ))
            .with_body(format!(r#"{{"status":"OK","transfer":{transfer}}}"#))
            .create_async()
            .await;
        let delete = server
            .mock("POST", "/files/delete")
            .with_body(r#"{"status":"OK"}"#)
            .create_async()
            .await;

        let client = PutioApiClient::with_base_url("t".to_string(), server.url());
        let provider: &dyn Provider = &client;

        let transfers = provider.list_transfers().await.unwrap();
        assert_eq!(transfers.len(), 1);
        assert_eq!(provider.transfer(7.into()).await.unwrap().file_id, Some(3));
        assert_eq!(provider.file(3.into()).await.unwrap().name, "a.mkv");
        let added = provider
            .add_transfer(NewTransfer::link("magnet:?xt=urn:btih:abc", Some(9.into())))
            .await
            .unwrap();
        assert_eq!(added.id, 7);
        provider.delete_files(vec![3.into()]).await.unwrap();
        let link = provider.download_link(3.into()).await.unwrap();
        assert_eq!(link, client.get_download_url(3));
        assert_eq!(link, format!("{}/files/3/download", server.url()));
        let request = provider.download_request(&link).unwrap().build().unwrap();
        assert!(request.headers().contains_key("authorization"));

        list.assert_async().await;
        one.assert_async().await;
        details.assert_async().await;
        add.assert_async().await;
        delete.assert_async().await;
    }
}
