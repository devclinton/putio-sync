//! Real-Debrid against a mock server. Nothing here has run against a real account: the
//! answers are the shapes the API documentation gives.

use super::*;
use mockito::Matcher;

const TOKEN: &str = "SECRET-rd-token-0123456789";

fn rd(server: &mockito::ServerGuard) -> RealDebrid {
    RealDebrid::with_base_url(TOKEN.to_string(), server.url())
        .with_busy_delay(Duration::from_millis(1))
}

fn id(text: &str) -> RemoteId {
    text.parse().unwrap()
}

fn listed(id: &str, name: &str, status: &str, links: usize) -> String {
    let links: Vec<String> = (0..links)
        .map(|n| format!(r#""https://real-debrid.com/d/{id}{n}""#))
        .collect();
    format!(
        r#"{{"id":"{id}","filename":"{name}","hash":"h","bytes":30,"host":"real-debrid.com","split":2000,"progress":100,"status":"{status}","added":"2026-01-02T03:04:05.000Z","links":[{}],"ended":"2026-01-02T04:00:00.000Z","speed":7,"seeders":3}}"#,
        links.join(",")
    )
}

/// A torrent's page: `files` as (id, path, bytes, selected)
fn page(id: &str, name: &str, status: &str, files: &[(i64, &str, i64, u8)]) -> String {
    let chosen = files.iter().filter(|f| f.3 == 1).count();
    let files: Vec<String> = files
        .iter()
        .map(|(id, path, bytes, selected)| {
            format!(r#"{{"id":{id},"path":"{path}","bytes":{bytes},"selected":{selected}}}"#)
        })
        .collect();
    let one = listed(
        id,
        name,
        status,
        if status == "downloaded" { chosen } else { 0 },
    );
    format!(
        r#"{},"original_filename":"{name}","files":[{}]}}"#,
        one.trim_end_matches('}'),
        files.join(",")
    )
}

async fn get(server: &mut mockito::ServerGuard, path: &str, body: String) -> mockito::Mock {
    server
        .mock("GET", path)
        .match_query(Matcher::Any)
        .match_header("authorization", format!("Bearer {TOKEN}").as_str())
        .with_header("content-type", "application/json")
        .with_body(body)
        .create_async()
        .await
}

async fn unrestrict(
    server: &mut mockito::ServerGuard,
    link: &str,
    name: &str,
    size: i64,
) -> mockito::Mock {
    let download = format!("{}/dl/{name}", server.url());
    server
        .mock("POST", "/unrestrict/link")
        .match_body(Matcher::UrlEncoded("link".into(), link.into()))
        .with_body(format!(
            r#"{{"id":"X","filename":"{name}","mimeType":"video/x-matroska","filesize":{size},"link":"{link}","host":"real-debrid.com","chunks":16,"crc":1,"download":"{download}","streamable":1}}"#
        ))
        .create_async()
        .await
}

const PACK: &[(i64, &str, i64, u8)] = &[
    (1, "/Season 1/e1.mkv", 10, 1),
    (2, "/Season 1/e2.mkv", 20, 1),
    (3, "/sample.mkv", 5, 0),
    (4, "/Season 1/Subs/e1.srt", 1, 1),
];

#[test]
fn it_says_what_it_cannot_do() {
    let info = crate::provider_info(NAME).expect("registered");
    assert_eq!(info.label, "Real-Debrid");
    assert_eq!(info.capabilities, CAPABILITIES);
    // A .torrent file and nothing else of the optional features; links that run out, no
    // token on a download
    // and retry and search, which are done here the Real-Debrid way (071, step 9)
    assert_eq!(
        CAPABILITIES,
        Capabilities {
            torrent_file: true,
            retry_transfer: true,
            readd: true,
            search: true,
            ..Capabilities::default()
        }
    );
    let provider = crate::connect(NAME, crate::Credentials::Token("t".into())).unwrap();
    assert_eq!(provider.name(), "real-debrid");
    assert!(provider.as_putio().is_none());
    for feature in crate::Feature::ALL {
        let asked = crate::require(&*provider, feature);
        if [
            crate::Feature::TorrentFile,
            crate::Feature::RetryTransfer,
            crate::Feature::Readd,
            crate::Feature::Search,
        ]
        .contains(&feature)
        {
            asked.unwrap();
        } else {
            assert!(asked.unwrap_err().is_not_available());
        }
    }
    let refused = crate::connect(
        NAME,
        crate::Credentials::AppPassword {
            username: "u".into(),
            password: "p".into(),
        },
    );
    assert!(matches!(refused, Err(ClientError::AuthError(_))));
}

#[test]
fn ids_are_parsed_and_another_providers_are_refused() {
    assert_eq!(own(&id("rd:ABC")).unwrap(), Own::Torrent("ABC"));
    assert_eq!(own(&id("rd:ABC:12")).unwrap(), Own::File("ABC", 12));
    assert_eq!(own(&id("rd:ABC:d3")).unwrap(), Own::Dir("ABC", 3));
    for bad in ["fake:ABC", "rd:ABC:x", "rd::1", "7"] {
        let error = own(&id(bad)).unwrap_err();
        assert!(error.to_string().contains("not a Real-Debrid id"), "{bad}");
    }
}

#[test]
fn every_status_has_a_transfer_state() {
    let states = [
        ("magnet_conversion", "PREPARING_DOWNLOAD", false),
        ("waiting_files_selection", "WAITING", false),
        ("queued", "IN_QUEUE", false),
        ("downloading", "DOWNLOADING", false),
        ("compressing", "COMPLETING", false),
        ("uploading", "COMPLETING", false),
        ("downloaded", "COMPLETED", false),
        ("magnet_error", "ERROR", true),
        ("error", "ERROR", true),
        ("virus", "ERROR", true),
        ("dead", "ERROR", true),
        ("something_new", "IN_QUEUE", false),
    ];
    let provider = RealDebrid::with_base_url(TOKEN.into(), "http://rd.invalid");
    for (status, state, failed) in states {
        let torrent: Torrent = serde_json::from_str(&listed("T", "name", status, 0)).unwrap();
        let transfer = provider.as_transfer(&torrent, None).unwrap();
        assert_eq!(transfer.status, state, "{status}");
        assert_eq!(transfer.error_message.is_some(), failed, "{status}");
        assert_eq!(transfer.id.to_string(), "rd:T");
        assert_eq!(transfer.file_id, None, "{status}: no file without its page");
        assert_eq!(transfer.percent_done, Some(100));
        assert_eq!(transfer.down_speed, Some(7));
    }
}

#[tokio::test]
async fn the_account_is_read_and_a_bad_token_is_an_auth_failure() {
    let mut server = mockito::Server::new_async().await;
    let user = get(
        &mut server,
        "/user",
        r#"{"id":42,"username":"ada","email":"ada@example.invalid","points":1,"locale":"en","avatar":"https://a.invalid/a.png","type":"premium","premium":100,"expiration":"2027-01-01T00:00:00.000Z"}"#.into(),
    )
    .await;
    let account = rd(&server).account().await.unwrap();
    user.assert_async().await;
    assert_eq!(account.username, "ada");
    assert_eq!(account.user_id, 42);
    assert!(account.account_active);
    assert_eq!((account.disk.size, account.disk.used), (0, 0));

    let mut server = mockito::Server::new_async().await;
    server
        .mock("GET", "/user")
        .with_status(401)
        .with_body(r#"{"error":"bad_token","error_code":8}"#)
        .create_async()
        .await;
    let error = check_token(TOKEN, Some(&server.url())).await.unwrap_err();
    assert!(error.is_unauthorized(), "{error}");
}

#[tokio::test]
async fn usage_is_the_torrents_running_and_the_premium_left_not_a_quota() {
    let mut server = mockito::Server::new_async().await;
    get(
        &mut server,
        "/user",
        r#"{"id":42,"username":"ada","type":"premium","premium":864000}"#.into(),
    )
    .await;
    get(
        &mut server,
        "/torrents/activeCount",
        r#"{"nb":3,"limit":25}"#.into(),
    )
    .await;
    let usage = rd(&server).usage().await.unwrap();
    assert_eq!(usage.quota, None);
    assert_eq!(
        (usage.active_transfers, usage.transfer_limit),
        (Some(3), Some(25))
    );
    assert_eq!(usage.premium_days, Some(10));
}

#[tokio::test]
async fn the_token_is_never_in_what_is_printed() {
    let mut server = mockito::Server::new_async().await;
    server
        .mock("GET", "/user")
        .with_status(403)
        .with_body(r#"{"error":"permission_denied","error_code":9}"#)
        .create_async()
        .await;
    let provider = rd(&server);
    assert!(!format!("{provider:?}").contains(TOKEN));
    let error = provider.account().await.unwrap_err();
    assert!(!format!("{error} {error:?}").contains(TOKEN));
    // Nothing answers here: the error of a failed connection names no token either
    let nowhere = RealDebrid::with_base_url(TOKEN.into(), "http://127.0.0.1:1");
    let error = nowhere.account().await.unwrap_err();
    assert!(!format!("{error} {error:?}").contains(TOKEN));
}

#[tokio::test]
async fn a_magnet_is_added_and_every_file_is_chosen() {
    let mut server = mockito::Server::new_async().await;
    let added = server
        .mock("POST", "/torrents/addMagnet")
        .match_body(Matcher::UrlEncoded(
            "magnet".into(),
            "magnet:?xt=urn:btih:abc".into(),
        ))
        .with_status(201)
        .with_body(
            r#"{"id":"NEW1","uri":"https://api.real-debrid.com/rest/1.0/torrents/info/NEW1"}"#,
        )
        .expect(1)
        .create_async()
        .await;
    get(
        &mut server,
        "/torrents/info/NEW1",
        page("NEW1", "pack", "waiting_files_selection", PACK),
    )
    .await;
    let chosen = server
        .mock("POST", "/torrents/selectFiles/NEW1")
        .match_body(Matcher::UrlEncoded("files".into(), "all".into()))
        .with_status(204)
        .expect(1)
        .create_async()
        .await;

    let transfer = rd(&server)
        .add_transfer(NewTransfer::link("magnet:?xt=urn:btih:abc", None))
        .await
        .unwrap();

    added.assert_async().await;
    chosen.assert_async().await;
    assert_eq!(transfer.id.to_string(), "rd:NEW1");
    assert_eq!(transfer.status, "IN_QUEUE");
    assert_eq!(transfer.name, "pack");
}

#[tokio::test]
async fn a_magnet_the_account_already_has_answers_with_that_torrent() {
    const HASH: &str = "c12fe1c06bba254a9dc9f519b335aa7c1367a88a";
    let magnet = format!("magnet:?dn=pack&xt=urn:btih:{}", HASH.to_uppercase());
    let mut server = mockito::Server::new_async().await;
    let refused = server
        .mock("POST", "/torrents/addMagnet")
        .with_status(403)
        .with_body(r#"{"error":"torrent_already_active","error_code":33}"#)
        .expect(2)
        .create_async()
        .await;
    // Not in the list (yet): the refusal stands
    let empty = get(&mut server, "/torrents", "[]".to_string()).await;
    let error = rd(&server)
        .add_transfer(NewTransfer::link(&magnet, None))
        .await
        .unwrap_err();
    assert!(error.to_string().contains("error 33"), "{error}");
    empty.remove_async().await;

    let held = listed("HELD", "pack", "downloading", 0)
        .replace(r#""hash":"h""#, &format!(r#""hash":"{HASH}""#));
    get(&mut server, "/torrents", format!("[{held}]")).await;
    let transfer = rd(&server)
        .add_transfer(NewTransfer::link(&magnet, None))
        .await
        .unwrap();
    refused.assert_async().await;
    assert_eq!(transfer.id.to_string(), "rd:HELD");
    assert_eq!(transfer.status, "DOWNLOADING");
    assert_eq!(magnet_hash("magnet:?xt=urn:btih:MFRGGZDFMZTWQ2LK"), None);
}

#[tokio::test]
async fn a_torrent_file_is_put_and_a_web_link_is_refused() {
    let mut server = mockito::Server::new_async().await;
    let put = server
        .mock("PUT", "/torrents/addTorrent")
        .match_body(Matcher::Exact("d8:announce0:e".into()))
        .with_status(201)
        .with_body(r#"{"id":"NEW2","uri":"u"}"#)
        .expect(1)
        .create_async()
        .await;
    get(
        &mut server,
        "/torrents/info/NEW2",
        page(
            "NEW2",
            "one",
            "waiting_files_selection",
            &[(1, "/a.mkv", 9, 0)],
        ),
    )
    .await;
    // 202: "action already done" is a success too
    let chosen = server
        .mock("POST", "/torrents/selectFiles/NEW2")
        .with_status(202)
        .expect(1)
        .create_async()
        .await;
    let provider = rd(&server);
    provider
        .add_transfer(NewTransfer::torrent(
            "a.torrent",
            b"d8:announce0:e".to_vec(),
            None,
        ))
        .await
        .unwrap();
    put.assert_async().await;
    chosen.assert_async().await;

    let error = provider
        .add_transfer(NewTransfer::link("https://example.invalid/a.torrent", None))
        .await
        .unwrap_err();
    assert!(matches!(error, ClientError::Refused(_)), "{error}");
}

#[tokio::test]
async fn a_magnet_still_converting_gets_its_files_chosen_on_the_next_list() {
    let mut server = mockito::Server::new_async().await;
    server
        .mock("POST", "/torrents/addMagnet")
        .with_status(201)
        .with_body(r#"{"id":"SLOW","uri":"u"}"#)
        .create_async()
        .await;
    get(
        &mut server,
        "/torrents/info/SLOW",
        page("SLOW", "slow", "magnet_conversion", &[]),
    )
    .await;
    let chosen = server
        .mock("POST", "/torrents/selectFiles/SLOW")
        .with_status(204)
        .expect(1)
        .create_async()
        .await;
    let provider = rd(&server);
    let transfer = provider
        .add_transfer(NewTransfer::link("magnet:?xt=urn:btih:slow", None))
        .await
        .unwrap();
    assert_eq!(transfer.status, "PREPARING_DOWNLOAD");

    // Later: it waits for its files, and so does a torrent someone added on the site
    get(
        &mut server,
        "/torrents",
        format!(
            "[{},{}]",
            listed("SLOW", "slow", "waiting_files_selection", 0),
            listed("THEIRS", "theirs", "waiting_files_selection", 0)
        ),
    )
    .await;
    let transfers = provider.list_transfers().await.unwrap();
    chosen.assert_async().await;
    assert_eq!(transfers[0].status, "IN_QUEUE", "ours was started");
    assert_eq!(transfers[1].status, "WAITING", "theirs is left alone");
    assert!(transfers[1].status_message.is_some());
}

#[tokio::test]
async fn the_list_is_read_page_by_page() {
    let mut server = mockito::Server::new_async().await;
    let mut page_of = |n: &str, body: String| {
        server
            .mock("GET", "/torrents")
            .match_query(Matcher::AllOf(vec![
                Matcher::UrlEncoded("page".into(), n.into()),
                Matcher::UrlEncoded("limit".into(), "2".into()),
            ]))
            .with_header("X-Total-Count", "5")
            .with_body(body)
            .expect(1)
            .create()
    };
    let item = |id: &str| listed(id, id, "downloading", 0);
    let pages = [
        page_of("1", format!("[{},{}]", item("A"), item("B"))),
        page_of("2", format!("[{},{}]", item("C"), item("D"))),
        page_of("3", format!("[{}]", item("E"))),
    ];
    let transfers = rd(&server)
        .with_page_size(2)
        .list_transfers()
        .await
        .unwrap();
    for page in pages {
        page.assert_async().await;
    }
    let ids: Vec<String> = transfers.iter().map(|t| t.id.to_string()).collect();
    assert_eq!(ids, ["rd:A", "rd:B", "rd:C", "rd:D", "rd:E"]);
}

#[tokio::test]
async fn an_account_with_no_torrents_answers_204() {
    let mut server = mockito::Server::new_async().await;
    server
        .mock("GET", "/torrents")
        .match_query(Matcher::Any)
        .with_status(204)
        .create_async()
        .await;
    let provider = rd(&server);
    assert!(provider.list_transfers().await.unwrap().is_empty());
    let root = provider.list_files(0.into()).await.unwrap();
    assert!(root.files.is_empty());
    assert!(root.parent.is_folder);
}

/// One finished pack, one finished single file, one still downloading
async fn account(server: &mut mockito::ServerGuard) {
    get(
        server,
        "/torrents",
        format!(
            "[{},{},{}]",
            listed("PACK", "Show S01", "downloaded", 3),
            listed("ONE", "film.mkv", "downloaded", 1),
            listed("BUSY", "busy", "downloading", 0)
        ),
    )
    .await;
    get(
        server,
        "/torrents/info/PACK",
        page("PACK", "Show S01", "downloaded", PACK),
    )
    .await;
    get(
        server,
        "/torrents/info/ONE",
        page(
            "ONE",
            "film.mkv",
            "downloaded",
            &[(1, "/film.mkv", 30, 1), (2, "/film.nfo", 1, 0)],
        ),
    )
    .await;
}

#[tokio::test]
async fn finished_torrents_are_folders_and_files_with_text_ids() {
    let mut server = mockito::Server::new_async().await;
    account(&mut server).await;
    let provider = rd(&server);

    let root = provider.list_files(0.into()).await.unwrap();
    let seen: Vec<(String, &str, bool, i64)> = root
        .files
        .iter()
        .map(|f| (f.id.to_string(), f.name.as_str(), f.is_folder, f.size))
        .collect();
    assert_eq!(
        seen,
        [
            ("rd:PACK".to_string(), "Show S01", true, 31),
            ("rd:ONE:1".to_string(), "film.mkv", false, 30),
        ],
        "the unfinished torrent has no files, and a file not chosen is not listed"
    );
    assert_eq!(root.files[1].file_type, "VIDEO");
    assert_eq!(root.files[1].parent_id, Some(0.into()));

    // Inside the pack: the folder its paths name, then that folder's files and folder
    let top = provider.list_files(id("rd:PACK")).await.unwrap();
    assert_eq!(top.parent.id.to_string(), "rd:PACK");
    let names: Vec<_> = top
        .files
        .iter()
        .map(|f| (f.id.to_string(), f.name.clone()))
        .collect();
    assert_eq!(names, [("rd:PACK:d0".to_string(), "Season 1".to_string())]);
    let season = provider.list_files(id("rd:PACK:d0")).await.unwrap();
    let names: Vec<_> = season
        .files
        .iter()
        .map(|f| (f.id.to_string(), f.name.clone(), f.is_folder))
        .collect();
    assert_eq!(
        names,
        [
            ("rd:PACK:d1".to_string(), "Subs".to_string(), true),
            ("rd:PACK:1".to_string(), "e1.mkv".to_string(), false),
            ("rd:PACK:2".to_string(), "e2.mkv".to_string(), false),
        ]
    );
    assert_eq!(season.files[1].parent_id, Some(id("rd:PACK:d0")));
    let srt = provider.file(id("rd:PACK:4")).await.unwrap();
    assert_eq!(
        (srt.name.as_str(), srt.parent_id),
        ("e1.srt", Some(id("rd:PACK:d1")))
    );
    assert!(provider
        .file(id("rd:PACK:3"))
        .await
        .unwrap_err()
        .is_not_found());

    // The walk the sync does finds each file once, under the pack's folders
    let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
    let walk = crate::walk::walk_files(&provider, 2, deadline).await;
    assert!(walk.complete && walk.errors.is_empty(), "{:?}", walk.errors);
    let mut walked: Vec<String> = walk
        .files
        .iter()
        .filter(|f| !f.is_folder)
        .map(|f| f.path.clone())
        .collect();
    walked.sort();
    assert_eq!(
        walked,
        [
            "/Show S01/Season 1/Subs/e1.srt",
            "/Show S01/Season 1/e1.mkv",
            "/Show S01/Season 1/e2.mkv",
            "/film.mkv"
        ]
    );

    // The transfers say what each finished torrent left
    let transfers = provider.list_transfers().await.unwrap();
    let made: Vec<_> = transfers
        .iter()
        .map(|t| {
            (
                t.status.as_str(),
                t.file_id.as_ref().map(ToString::to_string),
            )
        })
        .collect();
    assert_eq!(
        made,
        [
            ("COMPLETED", Some("rd:PACK".to_string())),
            ("COMPLETED", Some("rd:ONE:1".to_string())),
            ("DOWNLOADING", None),
        ]
    );
}

#[tokio::test]
async fn a_link_is_the_files_place_among_the_chosen_and_is_asked_each_time() {
    let mut server = mockito::Server::new_async().await;
    account(&mut server).await;
    // The second chosen file (id 2) gets the second link
    let asked = unrestrict(&mut server, "https://real-debrid.com/d/PACK1", "e2.mkv", 20)
        .await
        .expect(2);
    let provider = rd(&server);
    let link = provider.download_link(id("rd:PACK:2")).await.unwrap();
    assert_eq!(link, format!("{}/dl/e2.mkv", server.url()));
    provider.download_link(id("rd:PACK:2")).await.unwrap();
    asked.assert_async().await;
    // The token stays with the API: the download request carries none
    let request = provider.download_request(&link).unwrap().build().unwrap();
    assert!(request.headers().get("authorization").is_none());
    // A folder has no link
    assert!(provider.download_link(id("rd:PACK")).await.is_err());
}

#[tokio::test]
async fn a_link_for_another_file_is_refused_not_downloaded() {
    let mut server = mockito::Server::new_async().await;
    account(&mut server).await;
    // The link for e1.mkv (10 bytes) comes back as e2.mkv (20 bytes)
    unrestrict(&mut server, "https://real-debrid.com/d/PACK0", "e2.mkv", 20).await;
    let provider = rd(&server);
    let error = provider.download_link(id("rd:PACK:1")).await.unwrap_err();
    assert!(matches!(error, ClientError::Refused(_)), "{error}");
    let message = error.to_string();
    assert!(
        message.contains("e1.mkv") && message.contains("e2.mkv"),
        "{message}"
    );
}

#[tokio::test]
async fn a_name_written_differently_passes_only_when_the_size_is_one_of_a_kind() {
    let mut server = mockito::Server::new_async().await;
    get(
        &mut server,
        "/torrents/info/TWIN",
        page(
            "TWIN",
            "twins",
            "downloaded",
            &[
                (1, "/a b.mkv", 10, 1),
                (2, "/c.mkv", 10, 1),
                (3, "/d e.mkv", 30, 1),
            ],
        ),
    )
    .await;
    // Two files of 10 bytes: the name has to match exactly
    unrestrict(
        &mut server,
        "https://real-debrid.com/d/TWIN0",
        "a.b.mkv",
        10,
    )
    .await;
    // One file of 30 bytes: the size says which it is
    unrestrict(
        &mut server,
        "https://real-debrid.com/d/TWIN2",
        "d.e.mkv",
        30,
    )
    .await;
    let provider = rd(&server);
    assert!(provider.download_link(id("rd:TWIN:1")).await.is_err());
    assert!(provider.download_link(id("rd:TWIN:3")).await.is_ok());
}

#[tokio::test]
async fn links_that_do_not_line_up_with_the_files_are_refused() {
    let mut server = mockito::Server::new_async().await;
    // Three chosen files and one link (Real-Debrid packed them into one archive)
    let body = page("RAR", "packed", "downloaded", PACK).replace(
        r#""links":["https://real-debrid.com/d/RAR0","https://real-debrid.com/d/RAR1","https://real-debrid.com/d/RAR2"]"#,
        r#""links":["https://real-debrid.com/d/RAR0"]"#,
    );
    assert!(body.contains(r#""links":["https://real-debrid.com/d/RAR0"]"#));
    get(&mut server, "/torrents/info/RAR", body).await;
    let none = server
        .mock("POST", "/unrestrict/link")
        .expect(0)
        .create_async()
        .await;
    let error = rd(&server).download_link(id("rd:RAR:1")).await.unwrap_err();
    assert!(matches!(error, ClientError::Refused(_)), "{error}");
    none.assert_async().await;
}

#[tokio::test]
async fn permanent_errors_are_not_retried_and_passing_ones_are() {
    // (status, error_code, permanent)
    let cases = [
        (403, 22, true),  // IP address not allowed
        (503, 24, true),  // file unavailable
        (451, 35, true),  // infringing file
        (403, 9, true),   // permission denied
        (403, 14, true),  // account locked
        (503, 21, false), // too many active downloads
        (503, 23, false), // traffic exhausted
        (503, 36, false), // fair usage limit
        (503, 25, false), // service unavailable
    ];
    for (status, code, permanent) in cases {
        let mut server = mockito::Server::new_async().await;
        account(&mut server).await;
        let asked = server
            .mock("POST", "/unrestrict/link")
            .with_status(status)
            .with_body(format!(r#"{{"error":"e","error_code":{code}}}"#))
            .expect(1)
            .create_async()
            .await;
        let error = rd(&server)
            .download_link(id("rd:PACK:1"))
            .await
            .unwrap_err();
        asked.assert_async().await;
        assert_eq!(
            matches!(error, ClientError::Refused(_)),
            permanent,
            "code {code}: {error}"
        );
        let message = error.to_string();
        assert!(
            message.contains(&format!("Real-Debrid error {code}")),
            "{message}"
        );
        if !permanent {
            assert!(message.contains("API error (503"), "{message}");
        }
    }
}

#[tokio::test]
async fn a_rate_limited_call_is_sent_again_after_a_pause() {
    let mut server = mockito::Server::new_async().await;
    // The first mock is used until it has had its one request: a 429, then the answer
    let refused = server
        .mock("GET", "/user")
        .with_status(429)
        .with_body(r#"{"error":"too_many_requests","error_code":34}"#)
        .expect(1)
        .create_async()
        .await;
    let user = get(
        &mut server,
        "/user",
        r#"{"id":1,"username":"ada","type":"free"}"#.into(),
    )
    .await;
    let account = rd(&server).account().await.unwrap();
    refused.assert_async().await;
    user.assert_async().await;
    assert!(!account.account_active, "a free account");

    // Refused every time: given up after the retries, as an error that is tried later
    let mut server = mockito::Server::new_async().await;
    let always = server
        .mock("GET", "/user")
        .with_status(503)
        .expect(1 + BUSY_RETRIES as usize)
        .create_async()
        .await;
    let error = rd(&server).account().await.unwrap_err();
    always.assert_async().await;
    assert!(error.to_string().contains("API error (503"), "{error}");
    assert!(!matches!(error, ClientError::Refused(_)));
}

#[tokio::test]
async fn requests_wait_their_turn_and_a_refused_one_counts() {
    let mut server = mockito::Server::new_async().await;
    let refused = server
        .mock("GET", "/user")
        .with_status(429)
        .expect(1)
        .create_async()
        .await;
    let ok = get(&mut server, "/user", r#"{"id":1,"username":"ada"}"#.into()).await;
    // Two requests in any 300 ms: the refused one and its second try use the window
    let window = Duration::from_millis(300);
    let provider = rd(&server).with_rate_limit(2, window);
    let started = Instant::now();
    provider.account().await.unwrap();
    assert!(started.elapsed() < window, "two requests fit the window");
    provider.account().await.unwrap();
    assert!(
        started.elapsed() >= window,
        "the third waited for the window: {:?}",
        started.elapsed()
    );
    refused.assert_async().await;
    ok.expect(2).assert_async().await;
}

#[tokio::test]
async fn only_a_whole_torrent_is_deleted() {
    let mut server = mockito::Server::new_async().await;
    account(&mut server).await;
    let pack = server
        .mock("DELETE", "/torrents/delete/PACK")
        .with_status(204)
        .expect(1)
        .create_async()
        .await;
    let one = server
        .mock("DELETE", "/torrents/delete/ONE")
        .with_status(204)
        .expect(1)
        .create_async()
        .await;
    let provider = rd(&server);

    // A one-file torrent goes with its file
    provider.delete_files(vec![id("rd:ONE:1")]).await.unwrap();
    one.assert_async().await;

    // A pack stays until its last chosen file is deleted; the file not chosen (3) is
    // not waited for
    let error = provider
        .delete_files(vec![id("rd:PACK:1")])
        .await
        .unwrap_err();
    assert!(matches!(error, ClientError::Refused(_)), "{error}");
    assert!(error.to_string().contains("other 2 file(s)"), "{error}");
    assert!(provider.delete_files(vec![id("rd:PACK:4")]).await.is_err());
    // A folder inside a torrent cannot be deleted
    assert!(provider.delete_files(vec![id("rd:PACK:d0")]).await.is_err());
    assert!(!pack.matched_async().await, "not before the last file");
    provider.delete_files(vec![id("rd:PACK:2")]).await.unwrap();
    pack.assert_async().await;
}

#[tokio::test]
async fn a_torrents_own_id_deletes_it_and_a_gone_torrent_is_done() {
    let mut server = mockito::Server::new_async().await;
    let gone = server
        .mock("DELETE", "/torrents/delete/PACK")
        .with_status(404)
        .with_body(r#"{"error":"unknown_ressource","error_code":7}"#)
        .expect(1)
        .create_async()
        .await;
    rd(&server).delete_files(vec![id("rd:PACK")]).await.unwrap();
    gone.assert_async().await;
}

#[tokio::test]
async fn cancel_removes_an_unfinished_torrent_and_refuses_a_finished_one() {
    let mut server = mockito::Server::new_async().await;
    account(&mut server).await;
    get(
        &mut server,
        "/torrents/info/BUSY",
        page("BUSY", "busy", "downloading", &[(1, "/a.mkv", 9, 1)]),
    )
    .await;
    let busy = server
        .mock("DELETE", "/torrents/delete/BUSY")
        .with_status(204)
        .expect(1)
        .create_async()
        .await;
    let pack = server
        .mock("DELETE", "/torrents/delete/PACK")
        .expect(0)
        .create_async()
        .await;
    let provider = rd(&server);
    provider
        .cancel_transfers(vec![id("rd:BUSY")])
        .await
        .unwrap();
    busy.assert_async().await;
    let error = provider
        .cancel_transfers(vec![id("rd:PACK")])
        .await
        .unwrap_err();
    assert!(matches!(error, ClientError::Refused(_)), "{error}");
    pack.assert_async().await;
    // One transfer by id
    let transfer = provider.transfer(id("rd:PACK")).await.unwrap();
    assert_eq!(transfer.status, "COMPLETED");
    assert_eq!(transfer.file_id, Some(id("rd:PACK")));
}

// Device sign-in and renewal (feature 071, step 6)

fn signin(expires_at: i64) -> device::Signin {
    device::Signin {
        token: TOKEN.to_string(),
        client_id: "made-id".to_string(),
        client_secret: "made-secret".to_string(),
        refresh_token: "refresh-1".to_string(),
        expires_at,
    }
}

async fn token_mock(server: &mut mockito::ServerGuard, code: &str, body: &str) -> mockito::Mock {
    server
        .mock("POST", "/oauth/v2/token")
        .match_body(Matcher::AllOf(vec![
            Matcher::UrlEncoded("client_id".into(), "made-id".into()),
            Matcher::UrlEncoded("client_secret".into(), "made-secret".into()),
            Matcher::UrlEncoded("code".into(), code.into()),
            Matcher::UrlEncoded(
                "grant_type".into(),
                "http://oauth.net/grant_type/device/1.0".into(),
            ),
        ]))
        .with_body(body)
        .expect(1)
        .create_async()
        .await
}

#[test]
fn the_sign_in_endpoints_are_beside_the_api() {
    assert_eq!(
        device::oauth_base(DEFAULT_BASE_URL),
        "https://api.real-debrid.com/oauth/v2"
    );
    assert_eq!(
        device::oauth_base("http://127.0.0.1:1/"),
        "http://127.0.0.1:1/oauth/v2"
    );
}

#[tokio::test]
async fn a_device_sign_in_waits_for_the_code_and_then_answers_tokens() {
    let mut server = mockito::Server::new_async().await;
    let base = server.url();
    server
        .mock("GET", "/oauth/v2/device/code")
        .match_query(Matcher::AllOf(vec![
            Matcher::UrlEncoded("client_id".into(), device::CLIENT_ID.into()),
            Matcher::UrlEncoded("new_credentials".into(), "yes".into()),
        ]))
        .with_body(r#"{"device_code":"DEV","user_code":"ABCD1234","interval":5,"expires_in":1800,"verification_url":"https://real-debrid.com/device"}"#)
        .create_async()
        .await;
    let code = device::start(Some(&base)).await.unwrap();
    assert_eq!(code.user_code, "ABCD1234");
    assert_eq!(code.verification_url, "https://real-debrid.com/device");
    assert_eq!((code.interval, code.expires_in), (5, 1800));

    // Not typed yet
    let waiting = server
        .mock("GET", "/oauth/v2/device/credentials")
        .match_query(Matcher::Any)
        .with_status(403)
        .with_body(r#"{"error":"action_pending","error_code":9}"#)
        .create_async()
        .await;
    assert!(device::check(Some(&base), "DEV").await.unwrap().is_none());
    waiting.remove_async().await;

    server
        .mock("GET", "/oauth/v2/device/credentials")
        .match_query(Matcher::AllOf(vec![
            Matcher::UrlEncoded("client_id".into(), device::CLIENT_ID.into()),
            Matcher::UrlEncoded("code".into(), "DEV".into()),
        ]))
        .with_body(r#"{"client_id":"made-id","client_secret":"made-secret"}"#)
        .create_async()
        .await;
    let exchanged = token_mock(
        &mut server,
        "DEV",
        r#"{"access_token":"ACCESS","expires_in":3600,"token_type":"Bearer","refresh_token":"refresh-1"}"#,
    )
    .await;
    let got = device::check(Some(&base), "DEV").await.unwrap().unwrap();
    exchanged.assert_async().await;
    assert_eq!(got.token, "ACCESS");
    assert_eq!(got.client_id, "made-id");
    assert_eq!(got.client_secret, "made-secret");
    assert_eq!(got.refresh_token, "refresh-1");
    let left = got.expires_at - device::now();
    assert!((3590..=3600).contains(&left), "{left}");
    // Nothing secret is printed
    let printed = format!("{got:?}");
    assert!(
        !printed.contains("ACCESS") && !printed.contains("made-secret"),
        "{printed}"
    );
}

fn user_body() -> &'static str {
    r#"{"id":1,"username":"alice","email":"a@example.com","type":"premium"}"#
}

#[tokio::test]
async fn a_token_about_to_run_out_is_renewed_first_and_the_new_one_saved() {
    let mut server = mockito::Server::new_async().await;
    let renewed = token_mock(
        &mut server,
        "refresh-1",
        r#"{"access_token":"NEW","expires_in":3600,"token_type":"Bearer","refresh_token":"refresh-2"}"#,
    )
    .await;
    let user = server
        .mock("GET", "/user")
        .match_header("authorization", "Bearer NEW")
        .with_body(user_body())
        .expect(2)
        .create_async()
        .await;
    let saved: Arc<Mutex<Vec<device::Signin>>> = Arc::default();
    let seen = saved.clone();
    let provider = rd(&server).with_signin(
        signin(device::now() + 60),
        Some(Arc::new(move |new| locked(&seen).push(new.clone()))),
    );

    assert_eq!(provider.account().await.unwrap().username, "alice");
    // Renewed once: the second call uses the new token as it is
    provider.account().await.unwrap();
    renewed.assert_async().await;
    user.assert_async().await;
    let saved = locked(&saved);
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].token, "NEW");
    assert_eq!(saved[0].refresh_token, "refresh-2");
    assert_eq!(saved[0].client_id, "made-id");
}

#[tokio::test]
async fn a_refused_token_is_renewed_once_and_the_call_sent_again() {
    let mut server = mockito::Server::new_async().await;
    server
        .mock("GET", "/user")
        .match_header("authorization", format!("Bearer {TOKEN}").as_str())
        .with_status(401)
        .with_body(r#"{"error":"bad_token","error_code":8}"#)
        .create_async()
        .await;
    server
        .mock("GET", "/user")
        .match_header("authorization", "Bearer NEW")
        .with_body(user_body())
        .create_async()
        .await;
    // An answer without a refresh token keeps the one in use
    let renewed = token_mock(
        &mut server,
        "refresh-1",
        r#"{"access_token":"NEW","expires_in":3600,"token_type":"Bearer"}"#,
    )
    .await;
    let saved: Arc<Mutex<Vec<device::Signin>>> = Arc::default();
    let seen = saved.clone();
    // Far from running out by the clock
    let provider = rd(&server).with_signin(
        signin(device::now() + 3000),
        Some(Arc::new(move |new| locked(&seen).push(new.clone()))),
    );
    assert_eq!(provider.account().await.unwrap().username, "alice");
    renewed.assert_async().await;
    assert_eq!(locked(&saved)[0].refresh_token, "refresh-1");
}

#[tokio::test]
async fn a_sign_in_that_cannot_be_renewed_is_a_refused_token() {
    let mut server = mockito::Server::new_async().await;
    server
        .mock("GET", "/user")
        .with_status(401)
        .with_body(r#"{"error":"bad_token","error_code":8}"#)
        .expect(1)
        .create_async()
        .await;
    server
        .mock("POST", "/oauth/v2/token")
        .with_status(403)
        .with_body(r#"{"error":"invalid_grant","error_code":9}"#)
        .create_async()
        .await;
    let provider = rd(&server).with_signin(signin(0), None);
    let error = provider.account().await.unwrap_err();
    assert!(error.to_string().contains(UNAUTHORIZED_MESSAGE), "{error}");
}

#[tokio::test]
async fn a_pasted_token_is_never_renewed() {
    let mut server = mockito::Server::new_async().await;
    server
        .mock("GET", "/user")
        .with_status(401)
        .with_body(r#"{"error":"bad_token","error_code":8}"#)
        .expect(1)
        .create_async()
        .await;
    let never = server
        .mock("POST", "/oauth/v2/token")
        .expect(0)
        .create_async()
        .await;
    assert!(rd(&server).account().await.is_err());
    never.assert_async().await;
}

#[tokio::test]
async fn a_failed_torrent_is_added_again_from_its_hash_and_the_failed_one_removed() {
    const HASH: &str = "0123456789abcdef0123456789abcdef01234567";
    let mut server = mockito::Server::new_async().await;
    let dead = page("DEAD", "pack", "dead", &[]).replace(
        r#""hash":"h""#,
        &format!(r#""hash":"{}""#, HASH.to_uppercase()),
    );
    get(&mut server, "/torrents/info/DEAD", dead).await;
    let removed = server
        .mock("DELETE", "/torrents/delete/DEAD")
        .with_status(204)
        .expect(1)
        .create_async()
        .await;
    let added = server
        .mock("POST", "/torrents/addMagnet")
        .match_body(Matcher::UrlEncoded(
            "magnet".into(),
            format!("magnet:?xt=urn:btih:{HASH}"),
        ))
        .with_status(201)
        .with_body(r#"{"id":"AGAIN","uri":"u"}"#)
        .expect(1)
        .create_async()
        .await;
    get(
        &mut server,
        "/torrents/info/AGAIN",
        page("AGAIN", "pack", "waiting_files_selection", PACK),
    )
    .await;
    let chosen = server
        .mock("POST", "/torrents/selectFiles/AGAIN")
        .with_status(204)
        .expect(1)
        .create_async()
        .await;

    let transfer = rd(&server).retry(id("rd:DEAD")).await.unwrap();
    assert_eq!(transfer.id, id("rd:AGAIN"));
    removed.assert_async().await;
    added.assert_async().await;
    chosen.assert_async().await;
}

#[tokio::test]
async fn only_a_failed_torrent_is_retried_and_a_failed_add_says_what_to_do() {
    const HASH: &str = "89abcdef0123456789abcdef0123456789abcdef";
    let mut server = mockito::Server::new_async().await;
    get(
        &mut server,
        "/torrents/info/BUSY",
        page("BUSY", "busy", "downloading", &[]),
    )
    .await;
    let error = rd(&server).retry(id("rd:BUSY")).await.unwrap_err();
    assert!(error.to_string().contains("has not failed"), "{error}");

    let failed = page("BAD", "bad", "magnet_error", &[])
        .replace(r#""hash":"h""#, &format!(r#""hash":"{HASH}""#));
    get(&mut server, "/torrents/info/BAD", failed).await;
    server
        .mock("DELETE", "/torrents/delete/BAD")
        .with_status(204)
        .create_async()
        .await;
    server
        .mock("POST", "/torrents/addMagnet")
        .with_status(400)
        .with_body(r#"{"error":"infringing_file","error_code":35}"#)
        .create_async()
        .await;
    let error = rd(&server)
        .retry(id("rd:BAD"))
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("was removed"), "{error}");
    assert!(
        error.contains(&format!("magnet:?xt=urn:btih:{HASH}")),
        "{error}"
    );
}

#[tokio::test]
async fn readd_removes_a_downloading_torrent_and_adds_it_again_from_its_hash() {
    const HASH: &str = "89ABCDEF0123456789abcdef0123456789abcdef";
    let mut server = mockito::Server::new_async().await;
    let busy = page("SLOW", "slow", "downloading", &[])
        .replace(r#""hash":"h""#, &format!(r#""hash":"{HASH}""#));
    get(&mut server, "/torrents/info/SLOW", busy).await;
    let removed = server
        .mock("DELETE", "/torrents/delete/SLOW")
        .with_status(204)
        .expect(1)
        .create_async()
        .await;
    let added = server
        .mock("POST", "/torrents/addMagnet")
        .match_body(Matcher::UrlEncoded(
            "magnet".into(),
            format!("magnet:?xt=urn:btih:{}", HASH.to_ascii_lowercase()),
        ))
        .with_status(201)
        .with_body(r#"{"id":"FRESH","uri":"u"}"#)
        .expect(1)
        .create_async()
        .await;
    get(
        &mut server,
        "/torrents/info/FRESH",
        page("FRESH", "slow", "downloading", &[]),
    )
    .await;

    let done = rd(&server).readd(id("rd:SLOW")).await.unwrap();
    assert_eq!(done.old_id, id("rd:SLOW"));
    assert_eq!(done.transfer.id, id("rd:FRESH"));
    removed.assert_async().await;
    added.assert_async().await;
}

#[tokio::test]
async fn search_matches_every_word_in_torrent_folder_and_file_names() {
    let mut server = mockito::Server::new_async().await;
    account(&mut server).await;
    let provider = rd(&server);

    let names = |found: Vec<FileEntry>| -> Vec<String> {
        found
            .into_iter()
            .map(|f| format!("{} {}", f.id, f.name))
            .collect()
    };
    // A file inside a pack, by a word of its name, in any case
    assert_eq!(
        names(provider.search("E2", 10).await.unwrap()),
        ["rd:PACK:2 e2.mkv"]
    );
    // A folder inside a pack, and the pack itself
    assert_eq!(
        names(provider.search("season", 10).await.unwrap()),
        ["rd:PACK:d0 Season 1"]
    );
    assert_eq!(
        names(provider.search("show s01", 10).await.unwrap()),
        ["rd:PACK Show S01"]
    );
    // Every word must be there; the one-file torrent is its file
    assert!(provider.search("show film", 10).await.unwrap().is_empty());
    assert_eq!(
        names(provider.search("film", 10).await.unwrap()),
        ["rd:ONE:1 film.mkv"]
    );
    // The limit, and nothing for nothing
    assert_eq!(provider.search("mkv", 2).await.unwrap().len(), 2);
    assert!(provider.search("  ", 10).await.unwrap().is_empty());
}

fn names(transfers: &[Transfer]) -> Vec<String> {
    let mut ids: Vec<String> = transfers.iter().map(|t| t.id.to_string()).collect();
    ids.sort();
    ids
}

#[tokio::test]
async fn with_ignore_and_a_ledger_only_putio_syncs_own_torrents_are_listed() {
    let mut server = mockito::Server::new_async().await;
    account(&mut server).await;
    let ledger = Arc::new(crate::MemoryLedger::default());
    ledger.added(NAME, "ONE").await.unwrap();

    // Without a ledger, `ignore` lists only what this process added: none here
    let alone = rd(&server).with_existing(Existing::Ignore);
    assert!(alone.list_transfers().await.unwrap().is_empty());

    let ignoring = rd(&server).with_existing(Existing::Ignore);
    assert!(ignoring.set_ledger(ledger.clone()));
    assert_eq!(names(&ignoring.list_transfers().await.unwrap()), ["rd:ONE"]);
    let root = ignoring.list_files(RemoteId::default()).await.unwrap();
    assert_eq!(root.files.len(), 1, "{:?}", root.files);
    assert!(ignoring.search("show", 10).await.unwrap().is_empty());
    assert_eq!(ignoring.search("film", 10).await.unwrap().len(), 1);

    // `download` lists every torrent, ledger or not
    let downloading = rd(&server).with_existing(Existing::Download);
    downloading.set_ledger(ledger);
    assert_eq!(downloading.list_transfers().await.unwrap().len(), 3);
}

#[tokio::test]
async fn an_added_torrent_is_kept_and_one_already_held_is_taken_as_ours() {
    const HASH: &str = "c12fe1c06bba254a9dc9f519b335aa7c1367a88a";
    let mut server = mockito::Server::new_async().await;
    server
        .mock("POST", "/torrents/addMagnet")
        .match_body(Matcher::UrlEncoded(
            "magnet".into(),
            "magnet:?xt=urn:btih:abc".into(),
        ))
        .with_status(201)
        .with_body(r#"{"id":"NEW1","uri":"u"}"#)
        .create_async()
        .await;
    get(
        &mut server,
        "/torrents/info/NEW1",
        page("NEW1", "pack", "downloading", &[]),
    )
    .await;
    server
        .mock("POST", "/torrents/addMagnet")
        .match_body(Matcher::UrlEncoded(
            "magnet".into(),
            format!("magnet:?xt=urn:btih:{HASH}"),
        ))
        .with_status(403)
        .with_body(r#"{"error":"torrent_already_active","error_code":33}"#)
        .create_async()
        .await;
    let held = listed("HELD", "mine", "downloading", 0)
        .replace(r#""hash":"h""#, &format!(r#""hash":"{HASH}""#));
    get(
        &mut server,
        "/torrents",
        format!(
            "[{held},{},{}]",
            listed("NEW1", "pack", "downloading", 0),
            listed("OTHER", "theirs", "downloading", 0)
        ),
    )
    .await;

    let ledger = Arc::new(crate::MemoryLedger::default());
    let provider = rd(&server).with_existing(Existing::Ignore);
    provider.set_ledger(ledger.clone());
    provider
        .add_transfer(NewTransfer::link("magnet:?xt=urn:btih:abc", None))
        .await
        .unwrap();
    let again = provider
        .add_transfer(NewTransfer::link(
            &format!("magnet:?xt=urn:btih:{HASH}"),
            None,
        ))
        .await
        .unwrap();
    assert_eq!(again.id, id("rd:HELD"));

    let kept = ledger.kept(NAME);
    assert_eq!(kept.ours.len(), 2);
    assert!(kept.ours.contains("NEW1") && kept.ours.contains("HELD"));
    // OTHER was neither added nor asked for: it stays out of the list
    assert_eq!(
        names(&provider.list_transfers().await.unwrap()),
        ["rd:HELD", "rd:NEW1"]
    );
}

#[tokio::test]
async fn after_a_restart_files_are_still_chosen_and_done_files_still_count() {
    let mut server = mockito::Server::new_async().await;
    account(&mut server).await;
    let ledger = Arc::new(crate::MemoryLedger::default());
    for torrent in ["PACK", "WAIT"] {
        ledger.added(NAME, torrent).await.unwrap();
    }

    // Before the restart: two of PACK's three chosen files are done
    let before = rd(&server);
    before.set_ledger(ledger.clone());
    for file in ["rd:PACK:1", "rd:PACK:2"] {
        assert!(before.delete_files(vec![id(file)]).await.is_err());
    }
    assert_eq!(ledger.kept(NAME).marks["PACK"].len(), 2);

    // After it, a new process with the same ledger deletes PACK with its last file
    let deleted = server
        .mock("DELETE", "/torrents/delete/PACK")
        .with_status(204)
        .expect(1)
        .create_async()
        .await;
    let after = rd(&server);
    after.set_ledger(ledger.clone());
    after.delete_files(vec![id("rd:PACK:4")]).await.unwrap();
    deleted.assert_async().await;
    let kept = ledger.kept(NAME);
    assert!(!kept.ours.contains("PACK") && !kept.marks.contains_key("PACK"));

    // And a torrent of ours still waiting for its files to be chosen gets them chosen
    let mut server = mockito::Server::new_async().await;
    get(
        &mut server,
        "/torrents",
        format!(
            "[{},{}]",
            listed("WAIT", "wait", "waiting_files_selection", 0),
            listed("THEIRS", "theirs", "waiting_files_selection", 0)
        ),
    )
    .await;
    let chosen = server
        .mock("POST", "/torrents/selectFiles/WAIT")
        .with_status(204)
        .expect(1)
        .create_async()
        .await;
    let theirs = server
        .mock("POST", "/torrents/selectFiles/THEIRS")
        .expect(0)
        .create_async()
        .await;
    let restarted = rd(&server);
    restarted.set_ledger(ledger);
    restarted.list_transfers().await.unwrap();
    chosen.assert_async().await;
    theirs.assert_async().await;
}

/// A ledger whose reads, or writes, fail until told otherwise
#[derive(Default)]
struct Flaky {
    inner: crate::MemoryLedger,
    reads_fail: std::sync::atomic::AtomicBool,
    writes_fail: std::sync::atomic::AtomicBool,
}

impl Flaky {
    fn failing(&self, flag: &std::sync::atomic::AtomicBool) -> ClientResult<()> {
        match flag.load(std::sync::atomic::Ordering::SeqCst) {
            true => Err(ClientError::InternalError("database is locked".to_string())),
            false => Ok(()),
        }
    }
}

impl Ledger for Flaky {
    fn load<'a>(&'a self, provider: &'a str) -> BoxFuture<'a, ClientResult<crate::Kept>> {
        Box::pin(async move {
            self.failing(&self.reads_fail)?;
            self.inner.load(provider).await
        })
    }
    fn added<'a>(&'a self, provider: &'a str, torrent: &'a str) -> BoxFuture<'a, ClientResult<()>> {
        Box::pin(async move {
            self.failing(&self.writes_fail)?;
            self.inner.added(provider, torrent).await
        })
    }
    fn mark<'a>(
        &'a self,
        provider: &'a str,
        torrent: &'a str,
        file: i64,
    ) -> BoxFuture<'a, ClientResult<()>> {
        self.inner.mark(provider, torrent, file)
    }
    fn forget<'a>(
        &'a self,
        provider: &'a str,
        torrent: &'a str,
    ) -> BoxFuture<'a, ClientResult<()>> {
        self.inner.forget(provider, torrent)
    }
}

#[tokio::test]
async fn with_ignore_a_ledger_that_cannot_be_read_is_an_error_not_an_empty_list() {
    let mut server = mockito::Server::new_async().await;
    account(&mut server).await;
    let ledger = Arc::new(Flaky::default());
    ledger.inner.added(NAME, "ONE").await.unwrap();
    ledger
        .reads_fail
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let provider = rd(&server).with_existing(Existing::Ignore);
    provider.set_ledger(ledger.clone());
    assert!(provider.list_transfers().await.is_err());

    // Read again once the database answers
    ledger
        .reads_fail
        .store(false, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(names(&provider.list_transfers().await.unwrap()), ["rd:ONE"]);

    // `download` lists every torrent even when the ledger cannot be read
    let ledger = Arc::new(Flaky::default());
    ledger
        .reads_fail
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let downloading = rd(&server).with_existing(Existing::Download);
    downloading.set_ledger(ledger);
    assert_eq!(downloading.list_transfers().await.unwrap().len(), 3);
}

#[tokio::test]
async fn a_torrent_the_ledger_could_not_save_is_saved_on_the_next_list() {
    let mut server = mockito::Server::new_async().await;
    account(&mut server).await;
    let ledger = Arc::new(Flaky::default());
    ledger
        .writes_fail
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let provider = rd(&server).with_existing(Existing::Ignore);
    provider.set_ledger(ledger.clone());
    provider.remember("ONE").await;
    assert!(ledger.inner.load(NAME).await.unwrap().ours.is_empty());

    ledger
        .writes_fail
        .store(false, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(names(&provider.list_transfers().await.unwrap()), ["rd:ONE"]);
    assert!(ledger.inner.load(NAME).await.unwrap().ours.contains("ONE"));
}

#[tokio::test]
async fn a_torrent_taken_but_not_started_is_an_answer_not_a_failed_add() {
    let mut server = mockito::Server::new_async().await;
    server
        .mock("POST", "/torrents/addMagnet")
        .with_status(201)
        .with_body(r#"{"id":"NEW1","uri":"x"}"#)
        .expect(1)
        .create_async()
        .await;
    server
        .mock("GET", "/torrents/info/NEW1")
        .with_status(500)
        .with_body(r#"{"error":"internal_error","error_code":-1}"#)
        .create_async()
        .await;
    let provider = rd(&server).with_existing(Existing::Ignore);
    let transfer = provider
        .add_transfer(NewTransfer::link("magnet:?xt=urn:btih:abc", None))
        .await
        .unwrap();
    assert_eq!(transfer.id.to_string(), "rd:NEW1");
    // It is ours, so it is listed and its files chosen later
    assert!(locked(&provider.ours).contains("NEW1"));
    assert!(locked(&provider.to_select).contains("NEW1"));
}

#[tokio::test]
async fn an_unfinished_torrent_is_never_deleted_for_its_files() {
    let mut server = mockito::Server::new_async().await;
    get(
        &mut server,
        "/torrents/info/BUSY",
        page("BUSY", "busy", "downloading", &[(1, "/a.mkv", 10, 0)]),
    )
    .await;
    let never = server
        .mock("DELETE", "/torrents/delete/BUSY")
        .expect(0)
        .create_async()
        .await;
    let error = rd(&server)
        .delete_files(vec![id("rd:BUSY:1")])
        .await
        .unwrap_err();
    assert!(error.to_string().contains("has not finished"), "{error}");
    never.assert_async().await;
}

#[tokio::test]
async fn a_pasted_token_replaces_a_code_sign_in_and_its_renewal() {
    let mut server = mockito::Server::new_async().await;
    let never = server
        .mock("POST", "/oauth/v2/token")
        .expect(0)
        .create_async()
        .await;
    server
        .mock("GET", "/user")
        .match_header("authorization", "Bearer PASTED")
        .with_body(user_body())
        .expect(1)
        .create_async()
        .await;
    let saved: Arc<Mutex<Vec<device::Signin>>> = Arc::default();
    let seen = saved.clone();
    // About to run out: it would be renewed on the next call
    let provider = rd(&server).with_signin(
        signin(device::now() + 60),
        Some(Arc::new(move |new| locked(&seen).push(new.clone()))),
    );
    // The config handing back the sign-in's own token changes nothing
    assert!(!provider.set_token(TOKEN.to_string()));
    assert!(provider.set_token("PASTED".to_string()));
    provider.account().await.unwrap();
    never.assert_async().await;
    assert!(
        locked(&saved).is_empty(),
        "the old sign-in is not written back"
    );
    assert!(provider.renewal.lock().await.is_none());
}

#[tokio::test]
async fn a_failed_renewal_waits_before_it_is_tried_again() {
    let mut server = mockito::Server::new_async().await;
    let tries = server
        .mock("POST", "/oauth/v2/token")
        .with_status(503)
        .with_body(r#"{"error":"service_unavailable","error_code":25}"#)
        .expect(1)
        .create_async()
        .await;
    server
        .mock("GET", "/user")
        .with_body(user_body())
        .expect(3)
        .create_async()
        .await;
    let provider = rd(&server)
        .with_signin(signin(device::now() + 60), None)
        .with_busy_delay(Duration::from_millis(1));
    for _ in 0..3 {
        provider.account().await.unwrap();
    }
    tries.assert_async().await;
}

#[test]
fn an_empty_torrent_id_is_never_put_ios_top_folder() {
    assert_ne!(torrent_id(""), RemoteId::default());
    assert_eq!(torrent_id("").to_string(), "rd:?");
}
