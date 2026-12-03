//! Setup-mode handlers (feature 013, `specs/013-setup-wizard/contracts/setup-api.md`).
//!
//! The Put.io token is accepted but never returned; the API token is returned once, by
//! `finish`; the setup code is never returned.

use crate::error::ApiError;
use crate::routes::arr::{browser_host, generate_password, target_of, SetupRequest, SetupTarget};
use crate::setup::{new_api_token, AccountSummary, LinkState, ProfileDraft, SetupState};
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use putio_sync_arr::discovery::{self, Limits};
use putio_sync_arr::setup::{self as arr_setup, Outcome, SetupInput};
use putio_sync_client::oob::{DeviceLink, OobCheck, LINK_URL};
use putio_sync_client::realdebrid::{self, RealDebrid};
use putio_sync_client::{FileEntry, Provider, ProviderInfo, PutioApiClient};
use putio_sync_core::config::{ArrConfig, ArrServer, ArrSettings, Config};
use putio_sync_core::profile;
use putio_sync_core::setup::{
    app_id_with_source, check_folder, check_preset, in_container, preset_choices, resolve_app_id,
    suggest_download_dir, suggest_watch_dir, FolderCheck, FolderChoice, APP_ID_HELP, APP_ID_VAR,
    APP_REGISTER_URL,
};
use putio_sync_download::{dry_run as run_dry_run, DRY_RUN_LIMIT};
use serde::{Deserialize, Deserializer};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tracing::{info, warn};

/// How long a device-link code stays valid
const LINK_EXPIRY: Duration = Duration::from_secs(10 * 60);

/// GET /setup/status (public)
pub async fn status(State(state): State<SetupState>) -> Json<Value> {
    let session = state.inner.session.lock().await;
    Json(json!({
        "setup_required": !session.finished,
        "reasons": session.reasons,
        "api_token_configured": state.api_token_configured(),
    }))
}

/// POST /setup/unlock: the middleware has checked the code
pub async fn unlock() -> StatusCode {
    StatusCode::NO_CONTENT
}

/// GET /setup/session: everything the wizard has chosen, without secrets
pub async fn session(State(state): State<SetupState>) -> Json<Value> {
    let session = state.inner.session.lock().await;
    let base = &session.base;
    let choices = &session.choices;
    let presets: Vec<Value> = preset_choices(&base.download)
        .into_iter()
        .map(|(name, label)| json!({ "name": name, "label": label }))
        .collect();
    let arr_enabled = session.arr.as_ref().is_some_and(|a| a.enabled);
    Json(json!({
        "reasons": session.reasons,
        "account": session.account,
        "download_dir": choices.download_dir,
        "preset": choices.preset.clone().or_else(|| base.download.preset.clone()),
        "folder_rules": choices.folders,
        "watch_dir": choices.watch_dir.clone().unwrap_or_else(|| {
            base.watch.enabled.then(|| base.watch.paths.first().cloned()).flatten()
        }),
        "metrics": choices.metrics.unwrap_or(base.metrics.enabled),
        "metrics_bind": choices.metrics_bind.clone().unwrap_or_else(|| base.metrics.bind.entries().join(", ")),
        "arr_enabled": arr_enabled,
        "app_id_available": resolve_app_id(base).is_some(),
        // Whether "link with a code" can be offered: Put.io needs an app ID for it,
        // Real-Debrid nothing (feature 071)
        "link_available": base.provider.name == realdebrid::NAME
            || resolve_app_id(base).is_some(),
        "app_id_source": app_id_with_source(base).map(|(_, source)| source),
        "app_register_url": APP_REGISTER_URL,
        "in_container": in_container(),
        // `GET /update` isn't served in setup mode; the wizard's guide link needs this
        "install_kind": putio_sync_update::channel::Channel::detect().kind(),
        // The provider the config being set up names (feature 069); `putio` when it
        // names none
        "provider": base.provider.name,
        "suggestions": {
            "download_dir": suggest_download_dir(Some(base)),
            "watch_dir": suggest_watch_dir(Some(base)),
        },
        "presets": presets,
    }))
}

/// Body of `PUT /setup/putio/app-id`
#[derive(Deserialize)]
pub struct AppIdBody {
    app_id: String,
}

/// PUT /setup/putio/app-id: the Put.io app ID that turns on the device link. It is kept
/// with the session and saved as `[putio] app_id` at finish.
pub async fn app_id_set(
    State(state): State<SetupState>,
    Json(body): Json<AppIdBody>,
) -> Result<Json<Value>, ApiError> {
    if std::env::var(APP_ID_VAR).is_ok_and(|v| !v.trim().is_empty()) {
        return Err(ApiError::Conflict(format!(
            "{APP_ID_VAR} sets the Put.io app ID; change it there."
        )));
    }
    let id = body.app_id.trim();
    if !putio_sync_core::config::valid_app_id(id) {
        return Err(ApiError::BadRequest(
            "Enter the app ID Put.io shows for the app: a number, e.g. 1234".into(),
        ));
    }
    let mut session = state.inner.session.lock().await;
    session.base.putio.app_id = Some(id.to_string());
    session.link = None;
    Ok(Json(json!({ "app_id_available": true })))
}

/// The provider the config being set up names, or 400 for a name this version lacks
async fn provider_info(state: &SetupState) -> Result<&'static ProviderInfo, ApiError> {
    let session = state.inner.session.lock().await;
    session
        .base
        .provider
        .info()
        .map_err(|e| ApiError::BadRequest(e.to_string()))
}

/// The app ID is Put.io's. A config that names another provider is told so (feature
/// 069).
async fn putio_sign_in(state: &SetupState) -> Result<(), ApiError> {
    let info = provider_info(state).await?;
    if info.name != putio_sync_client::DEFAULT_PROVIDER {
        return Err(ApiError::Client(
            putio_sync_client::ClientError::NotAvailable {
                provider: info.name,
                feature: "The device link",
            },
        ));
    }
    Ok(())
}

/// POST /setup/putio/link: ask the provider being set up (Put.io or Real-Debrid) for a
/// device-link code
pub async fn link_start(State(state): State<SetupState>) -> Result<Json<Value>, ApiError> {
    // Real-Debrid's device sign-in answers the same shape (feature 071); the route
    // keeps its name
    if provider_info(&state).await?.name == realdebrid::NAME {
        let base = state.inner.real_debrid_base_url.as_deref();
        let code = realdebrid::device::start(base)
            .await
            .map_err(|e| ApiError::ServiceUnavailable(e.to_string()))?;
        let body = json!({
            "code": code.user_code,
            "qr_code_url": Value::Null,
            "link_url": code.verification_url,
        });
        state.inner.session.lock().await.link = Some(LinkState {
            code: code.device_code,
            created_at: Instant::now(),
            expires_in: (code.expires_in > 0).then(|| Duration::from_secs(code.expires_in)),
        });
        return Ok(Json(body));
    }
    putio_sign_in(&state).await?;
    let app_id = {
        let session = state.inner.session.lock().await;
        resolve_app_id(&session.base)
    };
    let Some(app_id) = app_id else {
        return Err(ApiError::Conflict(APP_ID_HELP.into()));
    };
    let code = DeviceLink::with_base_url(&state.inner.putio_base_url)
        .request_code(&app_id)
        .await
        .map_err(|e| ApiError::ServiceUnavailable(e.to_string()))?;
    let body = json!({
        "code": code.code,
        "qr_code_url": code.qr_code_url,
        "link_url": LINK_URL,
    });
    state.inner.session.lock().await.link = Some(LinkState {
        code: code.code,
        created_at: Instant::now(),
        expires_in: None,
    });
    Ok(Json(body))
}

/// GET /setup/putio/link: whether the user has entered the code yet
pub async fn link_check(State(state): State<SetupState>) -> Result<Json<Value>, ApiError> {
    let link = {
        let session = state.inner.session.lock().await;
        if let (Some(account), Some(_)) = (&session.account, &session.choices.putio_token) {
            return Ok(Json(json!({ "state": "linked", "account": account })));
        }
        session.link.clone()
    };
    let Some(link) = link else {
        return Err(ApiError::BadRequest("No link code was requested".into()));
    };
    if link.created_at.elapsed() > link.expires_in.unwrap_or(LINK_EXPIRY) {
        return Ok(Json(json!({ "state": "expired" })));
    }
    if provider_info(&state).await?.name == realdebrid::NAME {
        let base = state.inner.real_debrid_base_url.as_deref();
        return match realdebrid::device::check(base, &link.code).await {
            Ok(None) => Ok(Json(json!({ "state": "pending" }))),
            Ok(Some(signin)) => {
                let account = connect(&state, signin.token.clone()).await?;
                state.inner.session.lock().await.choices.signin = Some(signin);
                info!(username = %account.username, "Real-Debrid linked");
                Ok(Json(json!({ "state": "linked", "account": account })))
            }
            Err(e) => Err(ApiError::ServiceUnavailable(e.to_string())),
        };
    }
    let checked = DeviceLink::with_base_url(&state.inner.putio_base_url)
        .check_code(&link.code)
        .await;
    match checked {
        Ok(OobCheck::Pending) => Ok(Json(json!({ "state": "pending" }))),
        Ok(OobCheck::Linked(token)) => {
            let account = connect(&state, token).await?;
            info!(username = %account.username, "Put.io linked");
            Ok(Json(json!({ "state": "linked", "account": account })))
        }
        Err(putio_sync_client::ClientError::AuthError(_)) => {
            Ok(Json(json!({ "state": "expired" })))
        }
        Err(e) => Err(ApiError::ServiceUnavailable(e.to_string())),
    }
}

/// Body of `POST /setup/putio/token`. Not `Debug`, so it can't be logged.
#[derive(Deserialize)]
pub struct TokenBody {
    token: String,
}

/// POST /setup/putio/token: a pasted token, for the provider the config names (the
/// route keeps its name; nothing is renamed for 069)
pub async fn putio_token(
    State(state): State<SetupState>,
    Json(body): Json<TokenBody>,
) -> Result<Json<Value>, ApiError> {
    let info = provider_info(&state).await?;
    let token = body.token.trim().to_string();
    if token.is_empty() {
        return Err(ApiError::BadRequest(format!(
            "Paste the {} token",
            info.label
        )));
    }
    let account = connect(&state, token).await?;
    info!(username = %account.username, provider = info.name, "Token accepted");
    Ok(Json(json!({ "account": account })))
}

/// Check `token` against the provider and keep it with the account. A token already
/// kept is replaced only by one that works.
async fn connect(state: &SetupState, token: String) -> Result<AccountSummary, ApiError> {
    let info = provider_info(state).await?;
    let account = if info.name == realdebrid::NAME {
        let base = state.inner.real_debrid_base_url.as_deref();
        match realdebrid::check_token(&token, base).await {
            Ok(account) => account,
            Err(e) if e.is_unauthorized() => {
                return Err(ApiError::BadRequest("Real-Debrid refused the token".into()))
            }
            Err(e) => {
                return Err(ApiError::ServiceUnavailable(format!(
                    "Real-Debrid could not be reached: {e}"
                )))
            }
        }
    } else {
        let client =
            PutioApiClient::with_base_url(token.clone(), state.inner.putio_base_url.clone());
        let probe = client.probe_account().await;
        if probe.unauthorized() {
            return Err(ApiError::BadRequest("Put.io refused the token".into()));
        }
        probe.result.map_err(|e| {
            ApiError::ServiceUnavailable(format!("Put.io could not be reached: {e}"))
        })?
    };
    let account = AccountSummary {
        username: account.username,
        used: u64::try_from(account.disk.used).unwrap_or(0),
        size: u64::try_from(account.disk.size).unwrap_or(0),
    };
    let mut session = state.inner.session.lock().await;
    session.choices.putio_token = Some(token);
    // A device sign-in is put back by its caller; a pasted token has none
    session.choices.signin = None;
    session.account = Some(account.clone());
    session.link = None;
    Ok(account)
}

/// The connected provider, or 400
async fn provider_client(state: &SetupState) -> Result<Arc<dyn Provider>, ApiError> {
    let info = provider_info(state).await?;
    let token = state.inner.session.lock().await.choices.putio_token.clone();
    let token =
        token.ok_or_else(|| ApiError::BadRequest(format!("Connect {} first", info.label)))?;
    if info.name == realdebrid::NAME {
        return Ok(match &state.inner.real_debrid_base_url {
            Some(base) => Arc::new(RealDebrid::with_base_url(token, base.clone())),
            None => Arc::new(RealDebrid::new(token)),
        });
    }
    Ok(Arc::new(PutioApiClient::with_base_url(
        token,
        state.inner.putio_base_url.clone(),
    )))
}

/// The provider's top-level folders. A provider without folders of the user's own
/// (Real-Debrid: one folder per torrent) has none to make rules for.
async fn root_folders(state: &SetupState) -> Result<Vec<FileEntry>, ApiError> {
    let client = provider_client(state).await?;
    if !client.capabilities().folders {
        return Ok(Vec::new());
    }
    let listing = client
        .list_files(0.into())
        .await
        .map_err(|e| ApiError::ServiceUnavailable(e.to_string()))?;
    Ok(listing
        .files
        .into_iter()
        .filter(|f| f.file_type == "FOLDER")
        .collect())
}

/// GET /setup/putio/folders: top-level folders, for folder rules
pub async fn putio_folders(State(state): State<SetupState>) -> Result<Json<Value>, ApiError> {
    let folders: Vec<Value> = root_folders(&state)
        .await?
        .into_iter()
        .map(|f| json!({ "name": f.name, "path": format!("/{}", f.name), "size": f.size }))
        .collect();
    Ok(Json(json!(folders)))
}

/// Body of the folder checks
#[derive(Debug, Deserialize)]
pub struct FolderBody {
    path: String,
    #[serde(default)]
    create: bool,
}

/// The folder a person typed: `~` and `~/x` are their home folder. Anything else is kept as
/// typed, so a relative path is refused by the check rather than resolved against the
/// daemon's working directory.
fn absolute(path: &str) -> PathBuf {
    let path = path.trim();
    if path == "~" || path.starts_with("~/") {
        if let Ok(expanded) = putio_sync_core::path_utils::expand_path(path) {
            return expanded;
        }
    }
    PathBuf::from(path)
}

/// POST /setup/folder/check
pub async fn folder_check(
    State(state): State<SetupState>,
    Json(body): Json<FolderBody>,
) -> Json<FolderCheck> {
    let used = state
        .inner
        .session
        .lock()
        .await
        .account
        .as_ref()
        .map(|a| a.used);
    Json(check_folder(&absolute(&body.path), used, body.create))
}

/// PUT /setup/folder: keep the folder when it is usable
pub async fn folder_set(State(state): State<SetupState>, Json(body): Json<FolderBody>) -> Response {
    let path = absolute(&body.path);
    let mut session = state.inner.session.lock().await;
    let used = session.account.as_ref().map(|a| a.used);
    let check = check_folder(&path, used, body.create);
    if !check.usable() {
        return (StatusCode::BAD_REQUEST, Json(json!(check))).into_response();
    }
    session.choices.download_dir = Some(path);
    Json(json!(check)).into_response()
}

/// Body of `PUT /setup/download`
#[derive(Debug, Deserialize)]
pub struct DownloadBody {
    #[serde(default)]
    preset: Option<String>,
    #[serde(default)]
    folder_rules: Vec<FolderChoice>,
}

/// PUT /setup/download: the account-wide preset and top-level folder rules
pub async fn download_set(
    State(state): State<SetupState>,
    Json(body): Json<DownloadBody>,
) -> Result<StatusCode, ApiError> {
    let mut session = state.inner.session.lock().await;
    let preset = body.preset.filter(|p| !p.trim().is_empty());
    if let Some(name) = &preset {
        check_preset(&session.base.download, name)
            .map_err(|e| ApiError::BadRequest(e.to_string()))?;
    }
    let mut choices = session.choices.clone();
    choices.preset = preset;
    choices.folders = body.folder_rules;
    validate(
        &session.base,
        &choices,
        session.arr.as_ref(),
        session.profile.as_ref(),
    )?;
    session.choices = choices;
    Ok(StatusCode::NO_CONTENT)
}

/// POST /setup/watch/check
pub async fn watch_check(Json(body): Json<FolderBody>) -> Json<FolderCheck> {
    Json(check_folder(&absolute(&body.path), None, body.create))
}

/// `Some(None)` for an explicit `null`, `None` when the field is absent
fn present<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Option<String>>, D::Error> {
    Option::<String>::deserialize(d).map(Some)
}

/// Body of `PUT /setup/extras`
#[derive(Debug, Deserialize)]
pub struct ExtrasBody {
    #[serde(default, deserialize_with = "present")]
    watch_dir: Option<Option<String>>,
    #[serde(default)]
    metrics: Option<bool>,
    #[serde(default)]
    metrics_bind: Option<String>,
}

/// PUT /setup/extras: watch folder and metrics
pub async fn extras_set(
    State(state): State<SetupState>,
    Json(body): Json<ExtrasBody>,
) -> Result<StatusCode, ApiError> {
    let mut session = state.inner.session.lock().await;
    let mut choices = session.choices.clone();
    if let Some(watch) = body.watch_dir {
        let dir = watch.filter(|d| !d.trim().is_empty()).map(|d| absolute(&d));
        if let Some(dir) = &dir {
            if !check_folder(dir, None, false).usable() {
                return Err(ApiError::BadRequest(
                    "The watch folder can't be used".into(),
                ));
            }
        }
        choices.watch_dir = Some(dir);
    }
    if body.metrics.is_some() {
        choices.metrics = body.metrics;
    }
    if let Some(bind) = body.metrics_bind.filter(|b| !b.trim().is_empty()) {
        choices.metrics_bind = Some(bind.trim().to_string());
    }
    validate(
        &session.base,
        &choices,
        session.arr.as_ref(),
        session.profile.as_ref(),
    )?;
    session.choices = choices;
    Ok(StatusCode::NO_CONTENT)
}

/// The config `choices` would save, or 400 with why it is invalid
fn validate(
    base: &Config,
    choices: &putio_sync_core::setup::SetupChoices,
    arr: Option<&ArrConfig>,
    profile: Option<&ProfileDraft>,
) -> Result<Config, ApiError> {
    let mut choices = choices.clone();
    if let Some(arr) = arr {
        choices.arr = Some(arr.clone());
    }
    let mut config = base.clone();
    choices
        .apply(&mut config)
        .map_err(|e| ApiError::BadRequest(e.to_string()))?;
    if let Some(draft) = profile {
        config = with_profile(&config, draft)?.0;
    }
    Ok(config)
}

/// `config` with the usage profile applied, and the recommendations it came from
pub(crate) fn with_profile(
    config: &Config,
    draft: &ProfileDraft,
) -> Result<(Config, Vec<profile::Recommendation>, profile::Diff), ApiError> {
    let bad = |e: putio_sync_core::error::CoreError| ApiError::BadRequest(e.to_string());
    let recs = profile::plan(&draft.answers, &draft.found, &draft.overrides).map_err(bad)?;
    let (next, diff) = profile::rerun(config, &draft.answers, &draft.found, &recs).map_err(bad)?;
    // The rules only: the watch folder is made at finish, so the full check would refuse it
    putio_sync_core::rules::validate(&next.download.rules, &next.download.presets).map_err(bad)?;
    Ok((next, recs, diff))
}

/// The top-level Put.io folder names
async fn top_folders(state: &SetupState) -> Result<Vec<String>, ApiError> {
    let folders = root_folders(state).await?;
    Ok(folders.into_iter().map(|f| f.name).collect())
}

/// Whether the Tailscale socket is there, for the review screen's note
pub(crate) fn tailscale_found(config: &Config) -> bool {
    Path::new(&config.tailscale.socket_path()).exists()
}

/// GET /setup/profile/detect: the kinds the Put.io folders suggest (feature 056)
pub async fn profile_detect(State(state): State<SetupState>) -> Result<Json<Value>, ApiError> {
    let folders = top_folders(&state).await?;
    let found = profile::detect(&folders);
    let base = state.inner.session.lock().await.base.clone();
    Ok(Json(json!({
        "found": found,
        "folders": folders,
        "watch_dir": suggest_watch_dir(Some(&base)),
        "tailscale": tailscale_found(&base),
    })))
}

/// Body of `POST /setup/profile` and the Settings profile routes
#[derive(Debug, Deserialize)]
pub struct ProfileBody {
    /// None goes back to the manual path
    pub answers: Option<profile::Answers>,
    #[serde(default)]
    pub overrides: std::collections::BTreeMap<String, profile::Override>,
}

/// The review screen for `config` with `draft` applied
pub(crate) fn review(config: &Config, draft: &ProfileDraft) -> Result<(Config, Value), ApiError> {
    let (next, recs, diff) = with_profile(config, draft)?;
    let risks = putio_sync_core::assistant::risks_between(config, &next);
    let notes = profile::notes(&draft.answers, tailscale_found(config));
    Ok((
        next,
        json!({
            "recommendations": recs,
            "risks": risks,
            "notes": notes,
            "changes": diff.changes,
            "kept": diff.kept,
        }),
    ))
}

/// The answers with the watch folder as the setup saves it
pub(crate) fn normalized(mut answers: profile::Answers) -> profile::Answers {
    answers.watch = answers
        .watch
        .filter(|w| !w.as_os_str().is_empty())
        .map(|w| absolute(&w.to_string_lossy()));
    answers
}

/// POST /setup/profile: store the usage profile and return the review (feature 056)
pub async fn profile_set(
    State(state): State<SetupState>,
    Json(body): Json<ProfileBody>,
) -> Result<Response, ApiError> {
    let Some(answers) = body.answers.map(normalized) else {
        let mut session = state.inner.session.lock().await;
        session.profile = None;
        return Ok(StatusCode::NO_CONTENT.into_response());
    };
    answers
        .validate()
        .map_err(|e| ApiError::BadRequest(e.to_string()))?;
    if let Some(watch) = &answers.watch {
        if !check_folder(watch, None, false).usable() {
            return Err(ApiError::BadRequest(
                "The watch folder can't be used".into(),
            ));
        }
    }
    // Detect again rather than trust the client; an unreachable Put.io gives no folders
    let folders = top_folders(&state).await.unwrap_or_default();
    let draft = ProfileDraft {
        found: profile::detect(&folders),
        answers,
        overrides: body.overrides,
    };
    let mut session = state.inner.session.lock().await;
    let mut choices = session.choices.clone();
    if let Some(watch) = &draft.answers.watch {
        // Made at finish like the manual path's watch folder
        choices.watch_dir = Some(Some(watch.clone()));
    }
    let mut base = session.base.clone();
    choices
        .apply(&mut base)
        .map_err(|e| ApiError::BadRequest(e.to_string()))?;
    let (_, review) = review(&base, &draft)?;
    session.choices = choices;
    session.profile = Some(draft);
    Ok(Json(review).into_response())
}

/// The `[arr]` draft and what it resolves to
async fn arr_draft(state: &SetupState) -> Result<(Config, ArrSettings), ApiError> {
    let session = state.inner.session.lock().await;
    let mut config = session.base.clone();
    if let Some(arr) = &session.arr {
        config.arr = arr.clone();
    }
    let settings = config
        .resolve_arr()
        .map_err(|e| ApiError::BadRequest(e.to_string()))?;
    Ok((config, settings))
}

/// POST /setup/arr/discover: as `POST /arr/discover` (018)
pub async fn arr_discover(
    State(state): State<SetupState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    let (_, settings) = arr_draft(&state).await?;
    let saved: Vec<String> = settings.servers.iter().map(|s| s.url.clone()).collect();
    let gateway = arr_setup::SystemHosts::detect().gateway;
    let candidates = discovery::candidates(
        &saved,
        gateway.as_deref(),
        browser_host(&headers).as_deref(),
    );
    let found = discovery::discover(
        &state.inner.arr_discovery,
        candidates,
        state.inner.http.clone(),
        Limits::default(),
    )
    .await
    .map_err(|_| ApiError::Conflict("Discovery already running".into()))?;
    Ok(Json(json!(found)))
}

fn arr_input(
    config: &Config,
    headers: &HeaderMap,
    req: &SetupRequest,
    settings: &ArrSettings,
) -> Result<SetupInput, ApiError> {
    let (url, api_key) = target_of(req, settings)?;
    Ok(SetupInput {
        url,
        api_key,
        category: req.category.clone().filter(|c| !c.trim().is_empty()),
        hosts: arr_setup::candidate_hosts(browser_host(headers).as_deref(), req.host.as_deref()),
        port: config.api_port(),
        username: settings.username.clone(),
        disable_blackhole: req.disable_blackhole,
        password: settings.password.clone().unwrap_or_default(),
    })
}

/// POST /setup/arr/preview: as `POST /arr/setup/preview` (018); changes nothing
pub async fn arr_preview(
    State(state): State<SetupState>,
    headers: HeaderMap,
    Json(req): Json<SetupRequest>,
) -> Result<Json<Value>, ApiError> {
    let (config, settings) = arr_draft(&state).await?;
    let input = arr_input(&config, &headers, &req, &settings)?;
    Ok(Json(
        match arr_setup::preview(&input, state.inner.http.clone()).await {
            Ok(mut plan) => {
                plan.download_client.will_enable = !settings.enabled;
                plan.download_client.will_generate_password = settings.password.is_none();
                let mut body = json!(plan);
                body["ok"] = json!(true);
                body
            }
            Err(f) => json!({ "ok": false, "reason": f.reason, "detail": f.detail }),
        },
    ))
}

/// POST /setup/arr/run: as `POST /arr/setup` (018). Radarr/Sonarr change at once; the
/// download client settings are saved with the rest at finish.
pub async fn arr_run(
    State(state): State<SetupState>,
    headers: HeaderMap,
    Json(req): Json<SetupRequest>,
) -> Result<Json<Value>, ApiError> {
    let (mut config, before) = arr_draft(&state).await?;
    let (_, key) = target_of(&req, &before)?;
    // The download client is on, with a password, before Radarr/Sonarr is pointed at it
    config.arr.enabled = true;
    if !ArrSettings::password_from_env() && config.arr.password.as_deref().is_none_or(str::is_empty)
    {
        config.arr.password = Some(generate_password());
    }
    let settings = config
        .resolve_arr()
        .map_err(|e| ApiError::BadRequest(e.to_string()))?;
    let input = arr_input(&config, &headers, &req, &settings)?;
    let mut result = arr_setup::run(&input, state.inner.http.clone()).await;
    if result.outcome != Outcome::Failed {
        if req.remember && matches!(req.target, SetupTarget::Url { .. }) {
            if let (Some(url), Some(kind)) = (result.url.clone(), result.kind) {
                let normal = |u: &str| u.trim_end_matches('/').to_ascii_lowercase();
                match config
                    .arr
                    .servers
                    .iter_mut()
                    .find(|s| normal(&s.url) == normal(&url))
                {
                    Some(server) => {
                        server.kind = kind;
                        server.api_key = Some(key.clone());
                    }
                    None => config.arr.servers.push(ArrServer {
                        kind,
                        name: None,
                        url: url.trim_end_matches('/').to_string(),
                        api_key: Some(key.clone()),
                        category: None,
                    }),
                }
                result.remembered = true;
            }
        }
        state.inner.session.lock().await.arr = Some(config.arr);
    } else {
        warn!("Radarr/Sonarr auto-setup failed during setup");
    }
    Ok(Json(json!(result)))
}

/// POST /setup/dry-run: what the first sync would download
pub async fn dry_run(State(state): State<SetupState>) -> Result<Json<Value>, ApiError> {
    let config = {
        let session = state.inner.session.lock().await;
        if session.choices.download_dir.is_none() {
            return Err(ApiError::BadRequest(
                "Choose the download folder first".into(),
            ));
        }
        validate(
            &session.base,
            &session.choices,
            session.arr.as_ref(),
            session.profile.as_ref(),
        )?
    };
    let client = provider_client(&state).await?;
    let download = crate::extract_download_config(&config);
    let report = run_dry_run(&*client, &download, DRY_RUN_LIMIT)
        .await
        .map_err(|e| ApiError::ServiceUnavailable(format!("The dry run failed: {e}")))?;
    Ok(Json(json!(report)))
}

/// POST /setup/finish: save the config once and end setup mode
pub async fn finish(State(state): State<SetupState>) -> Result<Response, ApiError> {
    let mut session = state.inner.session.lock().await;
    if session.finished {
        return Err(ApiError::Conflict("Setup is already finished".into()));
    }
    let missing = session.choices.missing();
    if !missing.is_empty() {
        let names: Vec<&str> = missing
            .iter()
            .map(|m| if *m == "putio" { "account" } else { m })
            .collect();
        return Ok((
            StatusCode::BAD_REQUEST,
            Json(json!({
                "error": format!("Still to choose: {}", names.join(", ")),
                "missing": names,
            })),
        )
            .into_response());
    }
    let mut choices = session.choices.clone();
    let created = (!state.api_token_configured()).then(new_api_token);
    choices.api_token = created.clone();
    let config = validate(
        &session.base,
        &choices,
        session.arr.as_ref(),
        session.profile.as_ref(),
    )?;
    let watch = choices.watch_dir.clone().flatten();
    for (what, dir) in [("download", &choices.download_dir), ("watch", &watch)] {
        let Some(dir) = dir else { continue };
        // The watch folder was only checked as creatable; make it now, as the download one
        let check = check_folder(dir, None, true);
        if !check.usable() || !Path::new(dir).is_dir() {
            return Err(ApiError::BadRequest(format!(
                "The {what} folder {} can't be used: {}",
                dir.display(),
                check.error.unwrap_or_else(|| "not writable".into())
            )));
        }
        // The folder chosen here is the real one; mark it so a share that is not
        // mounted later is not taken for it (feature 073)
        if what == "download" {
            putio_sync_core::setup::write_folder_marker(dir).map_err(|e| {
                ApiError::BadRequest(format!(
                    "Could not mark {} as the download folder: {e}",
                    dir.display()
                ))
            })?;
        }
    }
    config
        .save_setup(&state.inner.config_path, created.is_some())
        .map_err(|e| {
            ApiError::InternalError("Could not write the config file".into())
                .with_details(e.to_string())
        })?;
    session.finished = true;
    drop(session);
    let kinds: Vec<&str> = config
        .profile
        .iter()
        .flat_map(|p| p.kinds.iter().map(|k| k.as_str()))
        .collect();
    info!(
        path = %state.inner.config_path.display(),
        api_token_created = created.is_some(),
        profile = %kinds.join(","),
        "Setup finished; config saved"
    );
    state.mark_finished();
    Ok(Json(match created {
        Some(token) => json!({ "api_token": token }),
        None => json!({}),
    })
    .into_response())
}

/// Body of `PUT /setup/usage-stats`
#[derive(Debug, Deserialize)]
pub struct UsageStatsBody {
    enabled: bool,
}

/// GET /setup/usage-stats: the exact payload a copy with these settings would send (feature
/// 072). Looking saves nothing: the id shown is a placeholder until setup is finished.
pub async fn usage_stats_show(State(state): State<SetupState>) -> Json<serde_json::Value> {
    let session = state.inner.session.lock().await;
    let inputs = putio_sync_core::usage_stats::Inputs {
        build: putio_sync_update::channel::Channel::detect()
            .kind()
            .to_string(),
        downloads_7d: 0,
        library_bytes: 0,
        crash_reports: false,
        ui: Default::default(),
    };
    let payload = putio_sync_core::usage_stats::payload(
        &session.base,
        &inputs,
        "00000000-0000-0000-0000-000000000000",
    );
    Json(json!({
        "payload": payload,
        "env_override": putio_sync_core::usage_stats::env_override(),
        "enabled": putio_sync_core::usage_stats::recording(&session.base.usage_stats),
    }))
}

/// PUT /setup/usage-stats: the answer, saved with the config by `finish`
pub async fn usage_stats_set(
    State(state): State<SetupState>,
    Json(body): Json<UsageStatsBody>,
) -> StatusCode {
    state.inner.session.lock().await.choices.usage_stats = Some(body.enabled);
    StatusCode::NO_CONTENT
}
