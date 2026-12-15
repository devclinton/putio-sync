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
use crate::transfers::ReaddError;
use futures_util::future::BoxFuture;
use std::fmt;
use std::sync::Arc;

/// The id a provider gives a file, folder or transfer
///
/// Put.io's ids are numbers, and a Put.io id is always the number: in memory, in the
/// database and in JSON, so nothing a Put.io install stores or sends changes. A provider
/// whose ids are not numbers gets a text id that starts with the provider's short name
/// and a colon (`rd:ABC123`). The prefix keeps a text id from ever looking like a number
/// (SQLite would store `"0123"` as `123`) and keeps two providers' ids apart.
///
/// Callers pass an id on without looking inside. Code that needs Put.io's number asks
/// with [`RemoteId::putio`] and gets an error, not a wrong number, for a text id.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RemoteId(Repr);

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Repr {
    Num(i64),
    Text(Arc<str>),
}

/// A text that is not an id: neither a number nor `provider:id`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidRemoteId(String);

impl fmt::Display for InvalidRemoteId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?} is not an id", self.0)
    }
}

impl std::error::Error for InvalidRemoteId {}

/// Whether `prefix` can start a text id: a provider's short name, lower-case letters
/// and digits starting with a letter
fn is_prefix(prefix: &str) -> bool {
    let mut chars = prefix.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
}

impl RemoteId {
    /// The id `id` of the provider whose short name is `provider`, as `provider:id`.
    /// Fails for a name that is not lower-case letters and digits, or an empty `id`.
    pub fn text(provider: &str, id: &str) -> Result<Self, InvalidRemoteId> {
        if !is_prefix(provider) || id.is_empty() {
            return Err(InvalidRemoteId(format!("{provider}:{id}")));
        }
        Ok(Self(Repr::Text(format!("{provider}:{id}").into())))
    }

    /// The number, when the id is one (always, for Put.io)
    pub fn number(&self) -> Option<i64> {
        match &self.0 {
            Repr::Num(n) => Some(*n),
            Repr::Text(_) => None,
        }
    }

    /// The whole text of a text id, prefix included
    pub fn as_text(&self) -> Option<&str> {
        match &self.0 {
            Repr::Num(_) => None,
            Repr::Text(text) => Some(text),
        }
    }

    /// A text id's provider and the provider's own id: `("rd", "ABC123")`
    pub fn provider_id(&self) -> Option<(&str, &str)> {
        self.as_text().and_then(|text| text.split_once(':'))
    }

    /// The id as a log field: a number stays a number (so JSON logs keep `"file_id":7`),
    /// a text id is a string
    pub fn log(&self) -> Box<dyn tracing::field::Value + '_> {
        match &self.0 {
            Repr::Num(n) => Box::new(*n),
            Repr::Text(text) => Box::new(&**text),
        }
    }

    /// Put.io's number for this id, or an error for another provider's id
    pub fn putio(&self) -> ClientResult<i64> {
        self.number()
            .ok_or_else(|| ClientError::InternalError(format!("{self} is not a Put.io id")))
    }
}

impl From<i64> for RemoteId {
    fn from(id: i64) -> Self {
        Self(Repr::Num(id))
    }
}

/// Put.io's root folder, `0`: what a struct that derives `Default` starts with
impl Default for RemoteId {
    fn default() -> Self {
        Self(Repr::Num(0))
    }
}

/// So a function can take an id by value or by reference: `impl Into<RemoteId>`
impl From<&RemoteId> for RemoteId {
    fn from(id: &RemoteId) -> Self {
        id.clone()
    }
}

/// A number id equals its number; a text id equals no number
impl PartialEq<i64> for RemoteId {
    fn eq(&self, other: &i64) -> bool {
        self.number() == Some(*other)
    }
}

impl PartialEq<RemoteId> for i64 {
    fn eq(&self, other: &RemoteId) -> bool {
        other == self
    }
}

/// Digits (with an optional minus) are a number id; `provider:id` is a text id; nothing
/// else is an id. The form a path parameter, a CLI argument and a stored text take.
impl std::str::FromStr for RemoteId {
    type Err = InvalidRemoteId;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        if let Ok(number) = s.parse::<i64>() {
            return Ok(number.into());
        }
        match s.split_once(':') {
            Some((provider, id)) => Self::text(provider, id),
            None => Err(InvalidRemoteId(s.to_string())),
        }
    }
}

impl fmt::Display for RemoteId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.0 {
            Repr::Num(n) => n.fmt(f),
            Repr::Text(text) => f.write_str(text),
        }
    }
}

/// A number id is a JSON number, as Put.io's ids have always been; a text id is a JSON
/// string
impl serde::Serialize for RemoteId {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match &self.0 {
            Repr::Num(n) => serializer.serialize_i64(*n),
            Repr::Text(text) => serializer.serialize_str(text),
        }
    }
}

/// Reads a JSON number, or a string in the form [`RemoteId::from_str`] takes
impl<'de> serde::Deserialize<'de> for RemoteId {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl serde::de::Visitor<'_> for Visitor {
            type Value = RemoteId;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a number or a provider:id string")
            }

            fn visit_i64<E: serde::de::Error>(self, v: i64) -> Result<RemoteId, E> {
                Ok(v.into())
            }

            fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<RemoteId, E> {
                i64::try_from(v).map(RemoteId::from).map_err(E::custom)
            }

            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<RemoteId, E> {
                v.parse().map_err(E::custom)
            }
        }
        deserializer.deserialize_any(Visitor)
    }
}

/// How an id is stored in SQLite: a number as an INTEGER, exactly as before, and a text
/// id as TEXT. Read back by the type of the stored value. The id columns are declared
/// `INTEGER` (or `INT` where they are a key), which keeps both as they are bound;
/// `putio-sync-db/tests/remote_id_storage.rs` pins that.
#[cfg(feature = "sqlite")]
mod sqlite {
    use super::{RemoteId, Repr};
    use sqlx::encode::IsNull;
    use sqlx::error::BoxDynError;
    use sqlx::sqlite::{Sqlite, SqliteTypeInfo, SqliteValueRef};
    use sqlx::{Decode, Encode, Type, TypeInfo, ValueRef};

    impl Type<Sqlite> for RemoteId {
        fn type_info() -> SqliteTypeInfo {
            <i64 as Type<Sqlite>>::type_info()
        }

        fn compatible(ty: &SqliteTypeInfo) -> bool {
            <i64 as Type<Sqlite>>::compatible(ty) || <str as Type<Sqlite>>::compatible(ty)
        }
    }

    impl<'q> Encode<'q, Sqlite> for RemoteId {
        fn encode_by_ref(
            &self,
            buf: &mut <Sqlite as sqlx::Database>::ArgumentBuffer,
        ) -> Result<IsNull, BoxDynError> {
            match &self.0 {
                Repr::Num(n) => <i64 as Encode<'q, Sqlite>>::encode_by_ref(n, buf),
                Repr::Text(text) => <String as Encode<'q, Sqlite>>::encode(text.to_string(), buf),
            }
        }
    }

    impl<'r> Decode<'r, Sqlite> for RemoteId {
        fn decode(value: SqliteValueRef<'r>) -> Result<Self, BoxDynError> {
            if value.type_info().name() == "TEXT" {
                let text = <&str as Decode<'r, Sqlite>>::decode(value)?;
                // A stored text is an id only in the prefixed form; a text of digits
                // would be a number SQLite failed to store as one, which no id column
                // allows
                return match text.split_once(':') {
                    Some((provider, id)) => Ok(RemoteId::text(provider, id)?),
                    None => Err(Box::new(super::InvalidRemoteId(text.to_string()))),
                };
            }
            Ok(<i64 as Decode<'r, Sqlite>>::decode(value)?.into())
        }
    }
}

/// What a provider can do beyond the core operations
///
/// `Default` is a provider that can do none of it. A feature that needs one of these
/// checks it first with [`require`] or [`putio_for`] and says "not available" when the
/// provider lacks it; the API reports the whole set so the UI can hide what is off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize)]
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
    /// A stalled transfer can be cancelled and added again from its magnet or hash
    /// ([`Provider::readd`])
    pub readd: bool,
    /// Finished transfers can be cleared from the list without deleting their files
    pub clean_transfers: bool,
    /// The provider calls a URL when a transfer finishes
    pub transfer_callback: bool,
    /// A file can be uploaded to the account
    pub upload: bool,
    /// A transfer can be added from a `.torrent` file, which is also what a watch
    /// folder needs
    pub torrent_file: bool,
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
        readd: true,
        clean_transfers: true,
        transfer_callback: true,
        upload: true,
        torrent_file: true,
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

/// How much of an account is in use (feature 071). A provider without a storage quota
/// has no `quota` and says what it limits instead.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct Usage {
    /// The storage quota in bytes; `None` where the provider has none
    pub quota: Option<Quota>,
    /// Transfers running now, where the provider limits how many run at once
    pub active_transfers: Option<u32>,
    /// The most transfers that may run at once
    pub transfer_limit: Option<u32>,
    /// Whole days of the paid plan left, where the provider says
    pub premium_days: Option<i64>,
}

/// A storage quota, in bytes
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct Quota {
    pub size: i64,
    pub used: i64,
    pub free: i64,
}

/// A cloud account that fetches torrents and links and serves the files back
pub trait Provider: Send + Sync + 'static {
    /// Short stable name, `"putio"`
    fn name(&self) -> &'static str;

    /// What this provider can do beyond the methods below
    fn capabilities(&self) -> Capabilities;

    /// The account and its space
    fn account(&self) -> BoxFuture<'_, ClientResult<AccountInfo>>;

    /// How much of the account is in use. The quota of [`Self::account`], unless the
    /// provider has none and says so.
    fn usage(&self) -> BoxFuture<'_, ClientResult<Usage>> {
        Box::pin(async {
            let disk = self.account().await?.disk;
            Ok(Usage {
                quota: Some(Quota {
                    size: disk.size,
                    used: disk.used,
                    free: disk.avail,
                }),
                ..Usage::default()
            })
        })
    }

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

    /// Start a failed transfer again ([`Feature::RetryTransfer`]). The answer is the
    /// transfer afterwards, whose id may be a new one.
    fn retry(&self, id: RemoteId) -> BoxFuture<'_, ClientResult<Transfer>> {
        let _ = id;
        Box::pin(async move {
            Err(ClientError::NotAvailable {
                provider: self.name(),
                feature: Feature::RetryTransfer.label(),
            })
        })
    }

    /// Cancel a transfer and add it again from its magnet or hash, into the same folder
    /// ([`Feature::Readd`]). Unlike [`Self::retry`] the transfer need not have failed: this
    /// is for one that has stalled. The answer carries the old id, which no longer exists,
    /// and the new transfer.
    ///
    /// A [`ClientError::Refused`] is the provider saying no (no magnet, or the add was
    /// refused after the cancel); anything [`ClientError::is_transient`] may be tried again.
    fn readd(&self, id: RemoteId) -> BoxFuture<'_, ClientResult<Readded>> {
        let _ = id;
        Box::pin(async move {
            Err(ClientError::NotAvailable {
                provider: self.name(),
                feature: Feature::Readd.label(),
            })
        })
    }

    /// The files and folders whose names match `query` ([`Feature::Search`]), at most
    /// `limit` of them
    fn search<'a>(
        &'a self,
        query: &'a str,
        limit: u32,
    ) -> BoxFuture<'a, ClientResult<Vec<FileEntry>>> {
        let _ = (query, limit);
        Box::pin(async move {
            Err(ClientError::NotAvailable {
                provider: self.name(),
                feature: Feature::Search.label(),
            })
        })
    }

    /// The Put.io client, when this is Put.io: the way to what only Put.io has
    fn as_putio(&self) -> Option<&PutioApiClient> {
        None
    }

    /// Sign in with `token` from the next request on. `true` when it differs from the
    /// one in use; `false` when it is the same, or this provider cannot change its
    /// token while running.
    fn set_token(&self, _token: String) -> bool {
        false
    }

    /// Keep what this provider must remember across restarts in `ledger` (071,
    /// FR-018). `true` when this provider uses one; Put.io keeps nothing of the kind.
    fn set_ledger(&self, ledger: std::sync::Arc<dyn crate::Ledger>) -> bool {
        let _ = ledger;
        false
    }

    /// The text before the colon in this provider's ids (`rd` in `rd:ABC`); `None` for
    /// Put.io, whose ids are numbers. It is how an id is matched to its provider when
    /// several run side by side.
    fn id_prefix(&self) -> Option<&'static str> {
        None
    }

    /// The providers behind this one, default first, when it is a set of several
    /// ([`crate::Providers`]); `None` for a single provider
    fn members(&self) -> Option<&[Arc<dyn Provider>]> {
        None
    }
}

/// A transfer cancelled and added again by [`Provider::readd`]
#[derive(Debug, Clone)]
pub struct Readded {
    /// The id of the transfer that was cancelled; it no longer exists
    pub old_id: RemoteId,
    /// The new transfer, with its own id
    pub transfer: Transfer,
}

/// A feature that only some providers have: one per [`Capabilities`] flag a user can
/// run into
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Feature {
    /// Folders: browsing, making and removing them
    Folders,
    /// Moving and renaming files and folders
    MoveRename,
    /// Saving a transfer into a chosen folder
    SaveIntoFolder,
    /// The provider's own subtitle lookup
    SubtitleLookup,
    /// The provider's MP4 conversion
    Mp4Conversion,
    /// Searching files by name
    Search,
    /// Retrying or adding again a failed transfer
    RetryTransfer,
    /// Cancelling a stalled transfer and adding it again
    Readd,
    /// Clearing finished transfers from the list
    CleanTransfers,
    /// A call from the provider when a transfer finishes
    TransferCallback,
    /// Uploading a file to the account
    Upload,
    /// Adding a transfer from a `.torrent` file
    TorrentFile,
}

impl Feature {
    /// Every feature, in the order of the [`Capabilities`] fields
    pub const ALL: [Feature; 12] = [
        Feature::Folders,
        Feature::MoveRename,
        Feature::SaveIntoFolder,
        Feature::SubtitleLookup,
        Feature::Mp4Conversion,
        Feature::Search,
        Feature::RetryTransfer,
        Feature::Readd,
        Feature::CleanTransfers,
        Feature::TransferCallback,
        Feature::Upload,
        Feature::TorrentFile,
    ];

    /// The name of the [`Capabilities`] field, which is also the key in the API
    pub fn key(self) -> &'static str {
        match self {
            Feature::Folders => "folders",
            Feature::MoveRename => "move_rename",
            Feature::SaveIntoFolder => "save_into_folder",
            Feature::SubtitleLookup => "subtitle_lookup",
            Feature::Mp4Conversion => "mp4_conversion",
            Feature::Search => "search",
            Feature::RetryTransfer => "retry_transfer",
            Feature::Readd => "readd",
            Feature::CleanTransfers => "clean_transfers",
            Feature::TransferCallback => "transfer_callback",
            Feature::Upload => "upload",
            Feature::TorrentFile => "torrent_file",
        }
    }

    /// The feature in a few plain words, for an error message or a log line
    pub fn label(self) -> &'static str {
        match self {
            Feature::Folders => "Folders",
            Feature::MoveRename => "Moving and renaming",
            Feature::SaveIntoFolder => "Saving into a chosen folder",
            Feature::SubtitleLookup => "Subtitle lookup",
            Feature::Mp4Conversion => "MP4 conversion",
            Feature::Search => "Search",
            Feature::RetryTransfer => "Retrying a transfer",
            Feature::Readd => "Adding a stalled transfer again",
            Feature::CleanTransfers => "Clearing finished transfers",
            Feature::TransferCallback => "Transfer callbacks",
            Feature::Upload => "Uploading a file",
            Feature::TorrentFile => "Adding a .torrent file",
        }
    }
}

impl Capabilities {
    /// What this provider or `other` can do: each ability either of them has
    pub fn or(self, other: Self) -> Self {
        Self {
            folders: self.folders || other.folders,
            move_rename: self.move_rename || other.move_rename,
            save_into_folder: self.save_into_folder || other.save_into_folder,
            subtitle_lookup: self.subtitle_lookup || other.subtitle_lookup,
            mp4_conversion: self.mp4_conversion || other.mp4_conversion,
            search: self.search || other.search,
            retry_transfer: self.retry_transfer || other.retry_transfer,
            readd: self.readd || other.readd,
            clean_transfers: self.clean_transfers || other.clean_transfers,
            transfer_callback: self.transfer_callback || other.transfer_callback,
            upload: self.upload || other.upload,
            torrent_file: self.torrent_file || other.torrent_file,
            authenticated_downloads: self.authenticated_downloads || other.authenticated_downloads,
            lasting_links: self.lasting_links || other.lasting_links,
        }
    }

    /// Whether the provider has `feature`
    pub fn has(&self, feature: Feature) -> bool {
        match feature {
            Feature::Folders => self.folders,
            Feature::MoveRename => self.move_rename,
            Feature::SaveIntoFolder => self.save_into_folder,
            Feature::SubtitleLookup => self.subtitle_lookup,
            Feature::Mp4Conversion => self.mp4_conversion,
            Feature::Search => self.search,
            Feature::RetryTransfer => self.retry_transfer,
            Feature::Readd => self.readd,
            Feature::CleanTransfers => self.clean_transfers,
            Feature::TransferCallback => self.transfer_callback,
            Feature::Upload => self.upload,
            Feature::TorrentFile => self.torrent_file,
        }
    }

    /// `Ok` when the provider called `provider` has `feature`, else
    /// [`ClientError::NotAvailable`]
    pub fn require(&self, provider: &'static str, feature: Feature) -> ClientResult<()> {
        if self.has(feature) {
            Ok(())
        } else {
            Err(ClientError::NotAvailable {
                provider,
                feature: feature.label(),
            })
        }
    }
}

/// Whether `id` is one of `provider`'s: a number is Put.io's, a text id belongs to the
/// provider with its prefix
fn owns(provider: &dyn Provider, id: &RemoteId) -> bool {
    match id.provider_id() {
        Some((prefix, _)) => provider.id_prefix() == Some(prefix),
        None => provider.id_prefix().is_none(),
    }
}

/// The provider that holds `id`. A single provider is its own answer, as it always
/// was; in a set of several it is the member whose ids look like `id`, and an id that
/// belongs to none of them (its provider was switched off) is an error.
pub fn owner<'a>(provider: &'a dyn Provider, id: &RemoteId) -> ClientResult<&'a dyn Provider> {
    let Some(members) = provider.members() else {
        return Ok(provider);
    };
    members
        .iter()
        .map(|member| &**member as &dyn Provider)
        .find(|member| owns(*member, id))
        .ok_or_else(|| {
            ClientError::ApiError(format!(
                "{id} belongs to a provider that is not in use in this install"
            ))
        })
}

/// The provider something new goes to when nothing chooses one: the provider itself,
/// or the default member of a set
pub fn default_of(provider: &dyn Provider) -> &dyn Provider {
    match provider.members() {
        Some([first, ..]) => &**first,
        _ => provider,
    }
}

/// Every provider in use, default first: the provider itself, or the members of a set
pub fn each(provider: &dyn Provider) -> Vec<&dyn Provider> {
    match provider.members() {
        Some(members) => members.iter().map(|member| &**member as _).collect(),
        None => vec![provider],
    }
}

/// The provider a new transfer goes to: the one that holds the folder it is saved
/// into, when a folder is given, else the default
pub fn target<'a>(
    provider: &'a dyn Provider,
    parent: Option<&RemoteId>,
) -> ClientResult<&'a dyn Provider> {
    match parent {
        Some(parent) if *parent != 0 => owner(provider, parent),
        _ => Ok(default_of(provider)),
    }
}

/// The provider called `name` among those in use (a single provider, or a member of a
/// set). A name that is not in use is refused, and nothing is sent anywhere.
pub fn named<'a>(provider: &'a dyn Provider, name: &str) -> ClientResult<&'a dyn Provider> {
    each(provider)
        .into_iter()
        .find(|member| member.name() == name)
        .ok_or_else(|| not_in_use(provider, name))
}

fn not_in_use(provider: &dyn Provider, name: &str) -> ClientError {
    let names: Vec<_> = each(provider).iter().map(|p| p.name()).collect();
    ClientError::Refused(format!(
        "\"{name}\" is not a provider in use in this install (in use: {})",
        names.join(", ")
    ))
}

/// [`named`] as a provider of its own, to hand to something that works with one
/// provider. `None` is the default one.
pub fn member(provider: &Arc<dyn Provider>, name: Option<&str>) -> ClientResult<Arc<dyn Provider>> {
    let Some(members) = provider.members() else {
        return match name {
            Some(name) if name != provider.name() => Err(not_in_use(&**provider, name)),
            _ => Ok(provider.clone()),
        };
    };
    match name {
        None => Ok(members[0].clone()),
        Some(name) => members
            .iter()
            .find(|member| member.name() == name)
            .cloned()
            .ok_or_else(|| not_in_use(&**provider, name)),
    }
}

/// The provider a new transfer goes to when the caller may name one: the named
/// provider, else what [`target`] says. A folder on one provider with another
/// provider's name is refused.
pub fn choose<'a>(
    provider: &'a dyn Provider,
    name: Option<&str>,
    parent: Option<&RemoteId>,
) -> ClientResult<&'a dyn Provider> {
    let by_folder = target(provider, parent)?;
    let Some(name) = name else {
        return Ok(by_folder);
    };
    let chosen = named(provider, name)?;
    if parent.is_some_and(|parent| *parent != 0) && chosen.name() != by_folder.name() {
        return Err(ClientError::Refused(format!(
            "that folder is on {}, not on {name}",
            by_folder.name()
        )));
    }
    Ok(chosen)
}

/// `Ok` when `provider` has `feature`, else [`ClientError::NotAvailable`]. Asked before
/// any work is done, so a feature a provider lacks is refused at once. With several
/// providers this asks the default one; where an id says which provider is meant, ask
/// with [`require_for`].
pub fn require(provider: &dyn Provider, feature: Feature) -> ClientResult<()> {
    let provider = default_of(provider);
    provider.capabilities().require(provider.name(), feature)
}

/// [`require`], asked of the provider that holds `id`
pub fn require_for(provider: &dyn Provider, id: &RemoteId, feature: Feature) -> ClientResult<()> {
    let provider = owner(provider, id)?;
    provider.capabilities().require(provider.name(), feature)
}

/// The Put.io client for a feature that is still written against Put.io. A provider
/// that is not Put.io gets [`ClientError::NotAvailable`], whether or not it says it has
/// the feature, until the feature is written for it. With several providers this is
/// the Put.io one, so what only Put.io has keeps working on the Put.io side.
pub fn putio_for(provider: &dyn Provider, feature: Feature) -> ClientResult<&PutioApiClient> {
    provider.as_putio().ok_or(ClientError::NotAvailable {
        provider: default_of(provider).name(),
        feature: feature.label(),
    })
}

/// [`putio_for`] for something done to `id`: an id that is another provider's gets
/// [`ClientError::NotAvailable`] in that provider's name
pub fn putio_for_id<'a>(
    provider: &'a dyn Provider,
    id: &RemoteId,
    feature: Feature,
) -> ClientResult<&'a PutioApiClient> {
    let owner = owner(provider, id)?;
    owner.as_putio().ok_or(ClientError::NotAvailable {
        provider: owner.name(),
        feature: feature.label(),
    })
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
    let provider = owner(provider, &id)?;
    if provider.capabilities().lasting_links {
        provider.download_link(id).await
    } else {
        Ok(String::new())
    }
}

/// Put.io's numbers for `ids`; an error if one is another provider's
fn numbers(ids: &[RemoteId]) -> ClientResult<Vec<i64>> {
    ids.iter().map(RemoteId::putio).collect()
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
            let parent = new.parent.as_ref().map(RemoteId::putio).transpose()?;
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
        Box::pin(async move { Ok(self.get_transfer_info(id.putio()?).await?.transfer) })
    }

    fn cancel_transfers(&self, ids: Vec<RemoteId>) -> BoxFuture<'_, ClientResult<()>> {
        Box::pin(async move { PutioApiClient::cancel_transfers(self, numbers(&ids)?).await })
    }

    fn list_files(&self, parent: RemoteId) -> BoxFuture<'_, ClientResult<FilesListResponse>> {
        Box::pin(async move { PutioApiClient::list_files(self, parent.putio()?).await })
    }

    fn file(&self, id: RemoteId) -> BoxFuture<'_, ClientResult<FileEntry>> {
        Box::pin(async move { Ok(self.get_file_details(id.putio()?).await?.file) })
    }

    fn download_link(&self, id: RemoteId) -> BoxFuture<'_, ClientResult<String>> {
        let link = id.putio().map(|id| self.get_download_url(id));
        Box::pin(async move { link })
    }

    fn download_request(&self, link: &str) -> ClientResult<reqwest::RequestBuilder> {
        self.authenticated_download_request(link)
    }

    fn download_client(&self) -> &reqwest::Client {
        PutioApiClient::download_client(self)
    }

    fn delete_files(&self, ids: Vec<RemoteId>) -> BoxFuture<'_, ClientResult<()>> {
        Box::pin(async move { PutioApiClient::delete_files(self, numbers(&ids)?).await })
    }

    fn retry(&self, id: RemoteId) -> BoxFuture<'_, ClientResult<Transfer>> {
        Box::pin(async move {
            let id = id.putio()?;
            PutioApiClient::retry_transfer(self, id).await?;
            Ok(self.get_transfer_info(id).await?.transfer)
        })
    }

    fn readd(&self, id: RemoteId) -> BoxFuture<'_, ClientResult<Readded>> {
        Box::pin(async move {
            match self.readd_transfer(id.putio()?).await {
                Ok(done) => Ok(Readded {
                    old_id: done.cancelled_id.into(),
                    transfer: done.transfer,
                }),
                // Nothing was cancelled, and asking again changes nothing
                Err(e @ ReaddError::NoMagnet(_)) => Err(ClientError::Refused(e.to_string())),
                Err(ReaddError::Client(e)) => Err(e),
                // The old transfer is gone, so asking again would find nothing: a
                // definite answer, whatever the add failed on. The magnet is not in it.
                Err(e @ ReaddError::AddFailed { .. }) => Err(ClientError::Refused(e.to_string())),
            }
        })
    }

    fn search<'a>(
        &'a self,
        query: &'a str,
        limit: u32,
    ) -> BoxFuture<'a, ClientResult<Vec<FileEntry>>> {
        Box::pin(self.search_files(query, limit))
    }

    fn as_putio(&self) -> Option<&PutioApiClient> {
        Some(self)
    }

    fn set_token(&self, token: String) -> bool {
        PutioApiClient::set_token(self, token)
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

    fn retry(&self, id: RemoteId) -> BoxFuture<'_, ClientResult<Transfer>> {
        (**self).retry(id)
    }

    fn readd(&self, id: RemoteId) -> BoxFuture<'_, ClientResult<Readded>> {
        (**self).readd(id)
    }

    fn search<'a>(
        &'a self,
        query: &'a str,
        limit: u32,
    ) -> BoxFuture<'a, ClientResult<Vec<FileEntry>>> {
        (**self).search(query, limit)
    }

    fn as_putio(&self) -> Option<&PutioApiClient> {
        (**self).as_putio()
    }

    fn set_token(&self, token: String) -> bool {
        (**self).set_token(token)
    }

    fn set_ledger(&self, ledger: Arc<dyn crate::Ledger>) -> bool {
        (**self).set_ledger(ledger)
    }

    fn id_prefix(&self) -> Option<&'static str> {
        (**self).id_prefix()
    }

    fn members(&self) -> Option<&[Arc<dyn Provider>]> {
        (**self).members()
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

    #[test]
    fn readd_is_a_feature_putio_has() {
        assert!(Feature::ALL.contains(&Feature::Readd));
        assert_eq!(Feature::Readd.key(), "readd");
        assert!(Capabilities::PUTIO.has(Feature::Readd));
        assert!(!Capabilities::default().has(Feature::Readd));
        assert!(Capabilities::default()
            .or(Capabilities::PUTIO)
            .has(Feature::Readd));
        let json = serde_json::to_value(Capabilities::PUTIO).unwrap();
        assert_eq!(json["readd"], true);
    }

    #[tokio::test]
    async fn the_default_readd_is_not_available() {
        let bare = Bare(reqwest::Client::new());
        let error = bare.readd(7.into()).await.unwrap_err();
        assert!(error.is_not_available(), "{error}");
        assert!(!error.is_transient());
        assert!(error.to_string().contains("bare"), "{error}");
    }

    #[tokio::test]
    async fn putio_readd_cancels_then_adds_the_magnet_into_the_same_folder() {
        let mut server = Server::new_async().await;
        let info = server
            .mock("GET", "/transfers/7")
            .with_header("content-type", "application/json")
            .with_body(r#"{"status":"OK","transfer":{"id":7,"name":"film","source":"magnet:?xt=urn:btih:abc","save_parent_id":55,"status":"DOWNLOADING","created_at":"2026-01-01T00:00:00Z"}}"#)
            .expect(1)
            .create_async()
            .await;
        let cancel = server
            .mock("POST", "/transfers/cancel")
            .match_body(mockito::Matcher::JsonString(
                r#"{"transfer_ids":"7"}"#.into(),
            ))
            .with_header("content-type", "application/json")
            .with_body(r#"{"status":"OK"}"#)
            .expect(1)
            .create_async()
            .await;
        let add = server
            .mock("POST", "/transfers/add")
            .match_body(mockito::Matcher::PartialJsonString(
                r#"{"url":"magnet:?xt=urn:btih:abc","save_parent_id":55}"#.into(),
            ))
            .with_header("content-type", "application/json")
            .with_body(
                r#"{"status":"OK","transfer":{"id":8,"name":"film","status":"DOWNLOADING","created_at":"2026-01-01T00:00:00Z","save_parent_id":55}}"#,
            )
            .expect(1)
            .create_async()
            .await;
        let client = PutioApiClient::with_base_url("test_token".to_string(), server.url());
        let done = Provider::readd(&client, 7.into()).await.unwrap();
        assert_eq!(done.old_id, RemoteId::from(7));
        assert_eq!(done.transfer.id, RemoteId::from(8));
        info.assert_async().await;
        cancel.assert_async().await;
        add.assert_async().await;
    }

    #[tokio::test]
    async fn putio_readd_without_a_magnet_is_refused_and_cancels_nothing() {
        let mut server = Server::new_async().await;
        server
            .mock("GET", "/transfers/7")
            .with_header("content-type", "application/json")
            .with_body(r#"{"status":"OK","transfer":{"id":7,"name":"film","save_parent_id":55,"status":"DOWNLOADING","created_at":"2026-01-01T00:00:00Z"}}"#)
            .create_async()
            .await;
        let cancel = server
            .mock("POST", "/transfers/cancel")
            .expect(0)
            .create_async()
            .await;
        let client = PutioApiClient::with_base_url("test_token".to_string(), server.url());
        let error = Provider::readd(&client, 7.into()).await.unwrap_err();
        assert!(matches!(error, ClientError::Refused(_)), "{error}");
        assert!(!error.is_transient());
        cancel.assert_async().await;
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
        assert_eq!(id.number(), Some(42));
        assert_eq!(id.putio().unwrap(), 42);
        assert_eq!(id.to_string(), "42");
    }

    #[test]
    fn a_text_id_carries_its_provider_and_is_never_a_number() {
        let id = RemoteId::text("rd", "ABC123").unwrap();
        assert_eq!(id.to_string(), "rd:ABC123");
        assert_eq!(id.provider_id(), Some(("rd", "ABC123")));
        assert_eq!(id.number(), None);
        let error = id.putio().unwrap_err();
        assert!(error.to_string().contains("rd:ABC123 is not a Put.io id"));
        // Digits after a prefix stay text: `rd:0123` is not 123
        let digits = RemoteId::text("rd", "0123").unwrap();
        assert_eq!(digits.to_string(), "rd:0123");
        assert_ne!(digits, RemoteId::from(123));
        for (provider, id) in [
            ("", "a"),
            ("RD", "a"),
            ("r d", "a"),
            ("1rd", "a"),
            ("rd", ""),
        ] {
            assert!(RemoteId::text(provider, id).is_err(), "{provider}:{id}");
        }
    }

    #[test]
    fn digits_parse_as_a_number_and_a_prefixed_text_as_text() {
        assert_eq!("42".parse::<RemoteId>().unwrap(), RemoteId::from(42));
        assert_eq!("-1".parse::<RemoteId>().unwrap(), RemoteId::from(-1));
        assert_eq!(
            "rd:ABC".parse::<RemoteId>().unwrap(),
            RemoteId::text("rd", "ABC").unwrap()
        );
        // The provider's own id may hold a colon
        let nested = "rd:a:b".parse::<RemoteId>().unwrap();
        assert_eq!(nested.provider_id(), Some(("rd", "a:b")));
        for bad in ["", "abc", ":x", "rd:", "12x", "99999999999999999999"] {
            assert!(bad.parse::<RemoteId>().is_err(), "{bad}");
        }
    }

    #[test]
    fn json_keeps_a_number_a_number_and_a_text_a_string() {
        let number = RemoteId::from(1_234_567_890_123);
        assert_eq!(serde_json::to_string(&number).unwrap(), "1234567890123");
        let text = RemoteId::text("rd", "ABC").unwrap();
        assert_eq!(serde_json::to_string(&text).unwrap(), r#""rd:ABC""#);

        let read = |json: &str| serde_json::from_str::<RemoteId>(json);
        assert_eq!(read("1234567890123").unwrap(), number);
        assert_eq!(read(r#""rd:ABC""#).unwrap(), text);
        assert_eq!(read(r#""42""#).unwrap(), RemoteId::from(42));
        for bad in [r#""abc""#, "1.5", "true", "null", "18446744073709551615"] {
            assert!(read(bad).is_err(), "{bad}");
        }
        // In a struct, as the API writes it
        #[derive(serde::Serialize)]
        struct Row {
            file_id: RemoteId,
        }
        assert_eq!(
            serde_json::to_string(&Row { file_id: 7.into() }).unwrap(),
            r#"{"file_id":7}"#
        );
    }

    #[tokio::test]
    async fn put_io_refuses_another_providers_id_without_a_request() {
        // No server: a call that reached the network would fail differently
        let putio = PutioApiClient::new("t".to_string());
        let provider: &dyn Provider = &putio;
        let id = || RemoteId::text("rd", "ABC").unwrap();
        let not_putio = |e: ClientError| e.to_string().contains("is not a Put.io id");
        assert!(not_putio(provider.file(id()).await.unwrap_err()));
        assert!(not_putio(provider.transfer(id()).await.unwrap_err()));
        assert!(not_putio(provider.list_files(id()).await.unwrap_err()));
        assert!(not_putio(provider.download_link(id()).await.unwrap_err()));
        assert!(not_putio(
            provider
                .delete_files(vec![1.into(), id()])
                .await
                .unwrap_err()
        ));
        assert!(not_putio(
            provider.cancel_transfers(vec![id()]).await.unwrap_err()
        ));
        assert!(not_putio(
            provider
                .add_transfer(NewTransfer::link("magnet:?xt=urn:btih:abc", Some(id())))
                .await
                .unwrap_err()
        ));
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
        assert_eq!(
            provider.transfer(7.into()).await.unwrap().file_id,
            Some(3.into())
        );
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
