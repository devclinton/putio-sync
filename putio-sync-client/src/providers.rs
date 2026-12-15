//! Several providers in one install (feature 071)
//!
//! [`Providers`] is a [`Provider`] made of others. Every id says whose it is (a number
//! is Put.io's, `rd:…` is Real-Debrid's), so a call about an id goes to the provider
//! that holds it, and a listing is the members' listings joined. The first member is
//! the default: something new goes there unless a folder says otherwise.
//!
//! The set is made only when more than one provider is in use. An install with one
//! provider never has one, so it runs exactly the code it ran before.
//!
//! What the set cannot answer as a whole, it does not guess:
//! - [`Provider::capabilities`] is empty. Ask the provider concerned, with
//!   [`crate::owner`], [`crate::default_of`], [`crate::require_for`].
//! - [`Provider::download_request`] is refused: a link does not say whose it is. Ask
//!   the owner of the file.
//!
//! When one provider is down, the others keep working. The root listing leaves the
//! failed provider's files out. The transfer list keeps the failed provider's last
//! good answer, because a transfer missing from that list reads as "deleted" to what
//! follows transfers; until a provider has answered once, the list fails as a whole.

use std::sync::{Arc, Mutex};

use futures_util::future::{join_all, BoxFuture};

use crate::{
    default_of, owner, target, AccountInfo, Capabilities, ClientError, ClientResult, FileEntry,
    FilesListResponse, NewTransfer, Provider, PutioApiClient, RemoteId, Transfer,
};

/// Several providers that answer as one. See the module text.
pub struct Providers {
    /// Default first
    members: Vec<Arc<dyn Provider>>,
    /// Each member's last good transfer list, in the order of `members`
    transfers: Mutex<Vec<Option<Vec<Transfer>>>>,
}

impl Providers {
    /// A set whose default is `default`. Two members of the same kind are refused: an
    /// id could not say which of them holds it.
    pub fn new(default: Arc<dyn Provider>, others: Vec<Arc<dyn Provider>>) -> ClientResult<Self> {
        let mut members = vec![default];
        members.extend(others);
        for (i, member) in members.iter().enumerate() {
            let twice = members[..i]
                .iter()
                .any(|m| m.name() == member.name() || m.id_prefix() == member.id_prefix());
            if member.members().is_some() {
                return Err(ClientError::InternalError(
                    "a set of providers cannot hold another set".to_string(),
                ));
            }
            if twice {
                return Err(ClientError::InternalError(format!(
                    "the provider {} is in the list twice",
                    member.name()
                )));
            }
        }
        let transfers = Mutex::new(vec![None; members.len()]);
        Ok(Self { members, transfers })
    }

    fn default_member(&self) -> &dyn Provider {
        default_of(self)
    }

    /// `ids` split by the member that holds them, in the order of `members`
    fn by_owner(&self, ids: Vec<RemoteId>) -> ClientResult<Vec<(&dyn Provider, Vec<RemoteId>)>> {
        let mut groups: Vec<(&dyn Provider, Vec<RemoteId>)> = Vec::new();
        for id in ids {
            let holder = owner(self, &id)?;
            match groups.iter_mut().find(|(m, _)| m.name() == holder.name()) {
                Some((_, group)) => group.push(id),
                None => groups.push((holder, vec![id])),
            }
        }
        Ok(groups)
    }
}

/// The first error of `results`, after every call was made
fn first_error(results: Vec<ClientResult<()>>) -> ClientResult<()> {
    results.into_iter().collect::<ClientResult<Vec<()>>>()?;
    Ok(())
}

impl Provider for Providers {
    /// The default member's name
    fn name(&self) -> &'static str {
        self.default_member().name()
    }

    /// Nothing: a set has no abilities of its own, so a check that forgets to ask the
    /// provider concerned says "not available" instead of going ahead
    fn capabilities(&self) -> Capabilities {
        Capabilities::default()
    }

    fn account(&self) -> BoxFuture<'_, ClientResult<AccountInfo>> {
        self.default_member().account()
    }

    fn usage(&self) -> BoxFuture<'_, ClientResult<crate::Usage>> {
        self.default_member().usage()
    }

    fn add_transfer<'a>(&'a self, new: NewTransfer<'a>) -> BoxFuture<'a, ClientResult<Transfer>> {
        match target(self, new.parent.as_ref()) {
            Ok(member) => member.add_transfer(new),
            Err(e) => Box::pin(async move { Err(e) }),
        }
    }

    /// Every member's transfers. A member that cannot answer shows the last list it
    /// gave, or none if it never answered; the list fails only when no member answers.
    fn list_transfers(&self) -> BoxFuture<'_, ClientResult<Vec<Transfer>>> {
        Box::pin(async move {
            let answers = join_all(self.members.iter().map(|m| m.list_transfers())).await;
            let none_answered = answers.iter().all(Result::is_err);
            let mut last = self.transfers.lock().unwrap_or_else(|e| e.into_inner());
            let mut all = Vec::new();
            for (i, answer) in answers.into_iter().enumerate() {
                match answer {
                    Ok(transfers) => {
                        all.extend(transfers.iter().cloned());
                        last[i] = Some(transfers);
                    }
                    Err(e) => match &last[i] {
                        Some(kept) => {
                            tracing::warn!(
                                provider = self.members[i].name(),
                                error = %e,
                                "Could not list this provider's transfers; showing the last list it gave"
                            );
                            all.extend(kept.iter().cloned());
                        }
                        None if none_answered => return Err(e),
                        None => tracing::warn!(
                            provider = self.members[i].name(),
                            error = %e,
                            "Could not list this provider's transfers; they are left out until it answers"
                        ),
                    },
                }
            }
            Ok(all)
        })
    }

    fn transfer(&self, id: RemoteId) -> BoxFuture<'_, ClientResult<Transfer>> {
        match owner(self, &id) {
            Ok(member) => member.transfer(id),
            Err(e) => Box::pin(async move { Err(e) }),
        }
    }

    fn cancel_transfers(&self, ids: Vec<RemoteId>) -> BoxFuture<'_, ClientResult<()>> {
        Box::pin(async move {
            let groups = self.by_owner(ids)?;
            first_error(join_all(groups.into_iter().map(|(m, ids)| m.cancel_transfers(ids))).await)
        })
    }

    /// The root is every member's root, joined; any other folder is its owner's. A
    /// member whose root cannot be listed is left out with a warning and the listing
    /// marked `partial`; it fails only when no member answers.
    fn list_files(&self, parent: RemoteId) -> BoxFuture<'_, ClientResult<FilesListResponse>> {
        if parent != 0 {
            return match owner(self, &parent) {
                Ok(member) => member.list_files(parent),
                Err(e) => Box::pin(async move { Err(e) }),
            };
        }
        Box::pin(async move {
            let answers = join_all(self.members.iter().map(|m| m.list_files(parent.clone()))).await;
            let mut joined: Option<FilesListResponse> = None;
            let mut failed = None;
            for (member, answer) in self.members.iter().zip(answers) {
                match answer {
                    Ok(listing) => match &mut joined {
                        Some(all) => {
                            all.total += listing.total;
                            all.files.extend(listing.files);
                        }
                        None => {
                            let mut parent = listing.parent;
                            // The joined root is id 0, also when the default member
                            // (whose root that is) did not answer
                            if parent.id != 0 {
                                parent.id = RemoteId::from(0);
                                parent.parent_id = None;
                            }
                            joined = Some(FilesListResponse {
                                cursor: None,
                                parent,
                                ..listing
                            })
                        }
                    },
                    Err(e) => {
                        tracing::warn!(
                            provider = member.name(),
                            error = %e,
                            "Could not list this provider's files; its files are left out this time"
                        );
                        failed.get_or_insert(e);
                    }
                }
            }
            match (joined, failed) {
                (Some(mut all), failed) => {
                    all.partial = failed.is_some();
                    Ok(all)
                }
                (None, Some(e)) => Err(e),
                (None, None) => Err(ClientError::InternalError("no provider".to_string())),
            }
        })
    }

    fn file(&self, id: RemoteId) -> BoxFuture<'_, ClientResult<FileEntry>> {
        match owner(self, &id) {
            Ok(member) => member.file(id),
            Err(e) => Box::pin(async move { Err(e) }),
        }
    }

    fn download_link(&self, id: RemoteId) -> BoxFuture<'_, ClientResult<String>> {
        match owner(self, &id) {
            Ok(member) => member.download_link(id),
            Err(e) => Box::pin(async move { Err(e) }),
        }
    }

    /// Refused: a link does not say which provider made it. The caller asks the owner
    /// of the file ([`crate::owner`]) for the request.
    fn download_request(&self, _link: &str) -> ClientResult<reqwest::RequestBuilder> {
        Err(ClientError::InternalError(
            "a download link was not matched to its provider".to_string(),
        ))
    }

    fn download_client(&self) -> &reqwest::Client {
        self.default_member().download_client()
    }

    fn delete_files(&self, ids: Vec<RemoteId>) -> BoxFuture<'_, ClientResult<()>> {
        Box::pin(async move {
            let groups = self.by_owner(ids)?;
            first_error(join_all(groups.into_iter().map(|(m, ids)| m.delete_files(ids))).await)
        })
    }

    fn retry(&self, id: RemoteId) -> BoxFuture<'_, ClientResult<Transfer>> {
        match owner(self, &id) {
            Ok(member) => member.retry(id),
            Err(e) => Box::pin(async move { Err(e) }),
        }
    }

    fn readd(&self, id: RemoteId) -> BoxFuture<'_, ClientResult<crate::Readded>> {
        match owner(self, &id) {
            Ok(member) => member.readd(id),
            Err(e) => Box::pin(async move { Err(e) }),
        }
    }

    /// Every member that can search, joined. A member whose search fails is left out
    /// with a warning; the search fails only when none answers.
    fn search<'a>(
        &'a self,
        query: &'a str,
        limit: u32,
    ) -> BoxFuture<'a, ClientResult<Vec<FileEntry>>> {
        Box::pin(async move {
            let searching: Vec<&Arc<dyn Provider>> = self
                .members
                .iter()
                .filter(|m| m.capabilities().has(crate::Feature::Search))
                .collect();
            if searching.is_empty() {
                return Err(ClientError::NotAvailable {
                    provider: self.name(),
                    feature: crate::Feature::Search.label(),
                });
            }
            let answers = join_all(searching.iter().map(|m| m.search(query, limit))).await;
            let mut found = Vec::new();
            let mut failed = None;
            let mut answered = false;
            for (member, answer) in searching.iter().zip(answers) {
                match answer {
                    Ok(files) => {
                        answered = true;
                        found.extend(files);
                    }
                    Err(e) => {
                        tracing::warn!(
                            provider = member.name(),
                            error = %e,
                            "Could not search this provider; its files are left out this time"
                        );
                        failed.get_or_insert(e);
                    }
                }
            }
            match failed {
                Some(e) if !answered => Err(e),
                _ => Ok(found),
            }
        })
    }

    /// The Put.io member, if there is one
    fn as_putio(&self) -> Option<&PutioApiClient> {
        self.members.iter().find_map(|m| m.as_putio())
    }

    /// `[auth] token` is the default member's
    fn set_token(&self, token: String) -> bool {
        self.default_member().set_token(token)
    }

    /// Every member that keeps something gets the ledger
    fn set_ledger(&self, ledger: Arc<dyn crate::Ledger>) -> bool {
        // Every member is given it: no short cut once one has said yes
        let mut any = false;
        for member in &self.members {
            any |= member.set_ledger(ledger.clone());
        }
        any
    }

    fn members(&self) -> Option<&[Arc<dyn Provider>]> {
        Some(&self.members)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{fake_id, FakeProvider};
    use crate::{each, putio_for, putio_for_id, require, require_for, Feature};
    use mockito::{Server, ServerGuard};

    const ROOT: &str = r#"{"files":[{"id":7,"name":"film.mkv","size":9,"file_type":"VIDEO","parent_id":0}],"parent":{"id":0,"name":"Your Files","size":0,"file_type":"FOLDER","parent_id":null},"total":1,"cursor":null,"status":"OK"}"#;

    async fn putio(server: &ServerGuard) -> Arc<dyn Provider> {
        Arc::new(PutioApiClient::with_base_url(
            "test_token".to_string(),
            server.url(),
        ))
    }

    fn fake() -> Arc<FakeProvider> {
        Arc::new(FakeProvider::new("http://fake.invalid").with_file("a", "other.mkv", 5))
    }

    #[tokio::test]
    async fn an_id_goes_to_the_provider_that_holds_it() {
        let mut server = Server::new_async().await;
        let details = server
            .mock("GET", "/files/7")
            .with_header("content-type", "application/json")
            .with_body(r#"{"file":{"id":7,"name":"film.mkv","size":9,"file_type":"VIDEO","parent_id":0},"status":"OK"}"#)
            .expect(1)
            .create_async()
            .await;
        let other = fake();
        let set = Providers::new(putio(&server).await, vec![other.clone()]).unwrap();

        assert_eq!(set.name(), "putio");
        assert_eq!(
            each(&set).iter().map(|p| p.name()).collect::<Vec<_>>(),
            ["putio", "fake"]
        );
        assert_eq!(set.file(7.into()).await.unwrap().name, "film.mkv");
        assert_eq!(set.file(fake_id("a")).await.unwrap().name, "other.mkv");
        details.assert_async().await;

        // A link is the owner's, and so is the request for it
        let link = set.download_link(fake_id("a")).await.unwrap();
        assert!(link.starts_with("http://fake.invalid/"), "{link}");
        assert!(set.download_request(&link).is_err());
        assert!(owner(&set, &fake_id("a"))
            .unwrap()
            .download_request(&link)
            .is_ok());

        // An id of a provider that is not in the set is refused, not sent to another
        let stray = RemoteId::text("rd", "X").unwrap();
        let error = set.file(stray.clone()).await.unwrap_err().to_string();
        assert!(error.contains("not in use"), "{error}");
        assert!(owner(&set, &stray).is_err());

        // Deleting ids of two providers reaches each with its own
        let gone = server
            .mock("POST", "/files/delete")
            .match_body(mockito::Matcher::Json(serde_json::json!({"file_ids": "7"})))
            .with_header("content-type", "application/json")
            .with_body(r#"{"status":"OK"}"#)
            .expect(1)
            .create_async()
            .await;
        set.delete_files(vec![7.into(), fake_id("a")])
            .await
            .unwrap();
        gone.assert_async().await;
        assert_eq!(other.deleted(), [fake_id("a")]);
    }

    #[tokio::test]
    async fn readd_goes_to_the_provider_that_holds_the_transfer() {
        let mut server = Server::new_async().await;
        let info = server
            .mock("GET", "/transfers/7")
            .with_header("content-type", "application/json")
            .with_body(r#"{"status":"OK","transfer":{"id":7,"name":"f","source":"magnet:?xt=urn:btih:abc","save_parent_id":0,"status":"DOWNLOADING","created_at":"2026-01-01T00:00:00Z"}}"#)
            .expect(1)
            .create_async()
            .await;
        let cancel = server
            .mock("POST", "/transfers/cancel")
            .with_header("content-type", "application/json")
            .with_body(r#"{"status":"OK"}"#)
            .expect(1)
            .create_async()
            .await;
        let add = server
            .mock("POST", "/transfers/add")
            .with_header("content-type", "application/json")
            .with_body(r#"{"status":"OK","transfer":{"id":9,"name":"f","status":"DOWNLOADING","created_at":"2026-01-01T00:00:00Z","save_parent_id":0}}"#)
            .expect(1)
            .create_async()
            .await;
        let set = Providers::new(putio(&server).await, vec![fake()]).unwrap();

        let done = set.readd(7.into()).await.unwrap();
        assert_eq!(done.old_id, RemoteId::from(7));
        assert_eq!(done.transfer.id, RemoteId::from(9));
        info.assert_async().await;
        cancel.assert_async().await;
        add.assert_async().await;

        // The fake lacks it, so its default answers; an id of no member is refused
        let error = set.readd(fake_id("a")).await.unwrap_err();
        assert!(error.is_not_available(), "{error}");
        assert!(error.to_string().contains("fake"), "{error}");
        let stray = RemoteId::text("rd", "X").unwrap();
        let error = set.readd(stray).await.unwrap_err().to_string();
        assert!(error.contains("not in use"), "{error}");
    }

    #[tokio::test]
    async fn a_provider_can_be_named() {
        use crate::{choose, member, named};
        let server = Server::new_async().await;
        let single = putio(&server).await;
        let set: Arc<dyn Provider> =
            Arc::new(Providers::new(single.clone(), vec![fake()]).unwrap());

        assert_eq!(named(&*set, "fake").unwrap().name(), "fake");
        assert_eq!(named(&*set, "putio").unwrap().name(), "putio");
        let error = named(&*set, "real-debrid").err().expect("not in use");
        assert!(error.to_string().contains("putio, fake"), "{error}");

        // Nothing named: the folder decides, else the default
        assert_eq!(choose(&*set, None, None).unwrap().name(), "putio");
        assert_eq!(choose(&*set, Some("fake"), None).unwrap().name(), "fake");
        assert_eq!(
            choose(&*set, Some("fake"), Some(&0.into())).unwrap().name(),
            "fake"
        );
        assert_eq!(
            choose(&*set, Some("putio"), Some(&7.into()))
                .unwrap()
                .name(),
            "putio"
        );
        // A folder on one provider with the other's name
        assert!(choose(&*set, Some("fake"), Some(&7.into())).is_err());

        assert_eq!(member(&set, None).unwrap().name(), "putio");
        assert_eq!(member(&set, Some("fake")).unwrap().name(), "fake");
        assert!(member(&set, Some("nope")).is_err());
        // One provider: itself, by its own name or none
        assert_eq!(member(&single, None).unwrap().name(), "putio");
        assert_eq!(member(&single, Some("putio")).unwrap().name(), "putio");
        assert!(member(&single, Some("fake")).is_err());
    }

    #[tokio::test]
    async fn the_gates_ask_the_provider_concerned() {
        let server = Server::new_async().await;
        let set = Providers::new(putio(&server).await, vec![fake()]).unwrap();

        // The set itself claims nothing
        assert_eq!(set.capabilities(), Capabilities::default());
        // No id: the default provider answers
        assert!(require(&set, Feature::Folders).is_ok());
        // An id: its owner answers
        assert!(require_for(&set, &7.into(), Feature::RetryTransfer).is_ok());
        let error = require_for(&set, &fake_id("a"), Feature::RetryTransfer).unwrap_err();
        assert!(error.is_not_available(), "{error}");
        assert!(error.to_string().contains("fake"), "{error}");
        // What is written against Put.io works on the Put.io side only
        assert!(putio_for(&set, Feature::Search).is_ok());
        assert!(putio_for_id(&set, &7.into(), Feature::Folders).is_ok());
        let error = putio_for_id(&set, &fake_id("a"), Feature::Folders)
            .err()
            .expect("not Put.io's");
        assert!(error.is_not_available(), "{error}");

        // With the other provider as the default, the default answers for itself
        let set = Providers::new(fake(), vec![putio(&server).await]).unwrap();
        assert_eq!(set.name(), "fake");
        assert!(require(&set, Feature::Folders).is_err());
        assert!(putio_for(&set, Feature::Folders).is_ok());
    }

    #[tokio::test]
    async fn the_root_is_every_provider_s_root_and_one_failure_does_not_empty_it() {
        let mut server = Server::new_async().await;
        let root = server
            .mock("GET", "/files/list")
            .match_query(mockito::Matcher::Any)
            .with_header("content-type", "application/json")
            .with_body(ROOT)
            .create_async()
            .await;
        let set = Providers::new(putio(&server).await, vec![fake()]).unwrap();
        let listing = set.list_files(0.into()).await.unwrap();
        let names: Vec<_> = listing.files.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["film.mkv", "other.mkv"]);
        assert_eq!(listing.total, 2);
        assert_eq!(listing.parent.name, "Your Files");
        assert!(!listing.partial);

        // Put.io stops answering: the other provider's files are still listed
        root.remove_async().await;
        server
            .mock("GET", "/files/list")
            .match_query(mockito::Matcher::Any)
            .with_status(400)
            .create_async()
            .await;
        let listing = set.list_files(0.into()).await.unwrap();
        let names: Vec<_> = listing.files.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["other.mkv"]);
        // Marked, so a sync does not take Put.io's files as gone; still the top, id 0
        assert!(listing.partial);
        assert_eq!(listing.parent.id, 0);
    }

    #[tokio::test]
    async fn a_provider_that_stops_answering_keeps_its_last_transfer_list() {
        let mut server = Server::new_async().await;
        let set = Providers::new(putio(&server).await, vec![fake()]).unwrap();

        // Never answered: the other provider's transfers are still listed
        let down = server
            .mock("GET", "/transfers/list")
            .with_status(400)
            .create_async()
            .await;
        assert!(set.list_transfers().await.unwrap().is_empty());
        down.remove_async().await;

        let up = server
            .mock("GET", "/transfers/list")
            .with_header("content-type", "application/json")
            .with_body(r#"{"transfers":[{"id":3,"name":"film","status":"DOWNLOADING","created_at":"2026-01-01T00:00:00","save_parent_id":0}],"status":"OK"}"#)
            .create_async()
            .await;
        let listed = set.list_transfers().await.unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, 3);
        up.remove_async().await;

        server
            .mock("GET", "/transfers/list")
            .with_status(400)
            .create_async()
            .await;
        let listed = set.list_transfers().await.unwrap();
        assert_eq!(listed.len(), 1, "the last good list is kept");
        assert_eq!(listed[0].id, 3);
    }

    #[tokio::test]
    async fn the_same_kind_twice_is_refused() {
        let server = Server::new_async().await;
        let error = Providers::new(putio(&server).await, vec![putio(&server).await])
            .err()
            .expect("twice");
        assert!(error.to_string().contains("twice"), "{error}");
    }

    #[tokio::test]
    async fn no_member_answering_fails_the_transfer_list() {
        let mut server = Server::new_async().await;
        server
            .mock("GET", "/transfers/list")
            .with_status(400)
            .create_async()
            .await;
        let set = Providers::new(putio(&server).await, vec![]).unwrap();
        assert!(set.list_transfers().await.is_err());
    }
}
