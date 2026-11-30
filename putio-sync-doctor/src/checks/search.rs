//! Release search (feature 068): whether the Prowlarr or Jackett set under `[search]`
//! answers `t=caps`. Skipped, with nothing sent, when no server is set.

use super::Ctx;
use crate::report::{Finding, Status};
use putio_sync_core::msg;
use putio_sync_precheck::search::{SearchError, Torznab};

pub(crate) async fn release_search(ctx: &Ctx) -> Finding {
    let search = &ctx.config.search;
    if !search.is_configured() {
        return Finding::skipped(msg!("Release search is not set up, so nothing was sent."));
    }
    let name = search.kind.label();
    let settings =
        msg!("Check the address and API key in Settings › Integrations › Release search.");
    let client = match Torznab::new(search) {
        Ok(client) => client,
        Err(_) => {
            return Finding::new(
                Status::Problem,
                msg!("The search server address is not a usable address."),
            )
            .suggest(settings)
        }
    };
    // An error never holds the address or the key, so it is safe in the report
    match client.caps().await {
        Ok(caps) if !caps.search => Finding::new(
            Status::Warning,
            msg!(
                "{0} answered, but its feed does not offer a plain search.",
                name
            ),
        )
        .suggest(msg!(
            "Use the Torznab feed of an indexer that supports searching by name."
        )),
        Ok(_) => Finding::ok(msg!("{0} answered at {1}.", name, client.server())),
        Err(SearchError::Key) => {
            Finding::new(Status::Problem, msg!("{0} refused the API key.", name)).suggest(settings)
        }
        Err(e @ (SearchError::Unreachable | SearchError::Timeout)) => Finding::new(
            Status::Problem,
            msg!("{0} could not be reached: {1}", name, e),
        )
        .suggest(msg!(
            "Check that the search server is running and that this machine can reach it."
        )),
        Err(e) => Finding::new(
            Status::Problem,
            msg!("{0} did not answer as a Torznab feed: {1}", name, e),
        )
        .suggest(settings),
    }
}
