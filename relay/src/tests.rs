//! The relay end to end, in this process: a real server on a port of the loopback address, spoken to over TLS with
//! the certificate pinned, as Limoniter will. Nothing reaches beyond this computer.

use crate::certs;
use crate::pass::Passes;
use crate::settings::Settings;
use crate::{Running, Server};
use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-relay-e2e-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn settings(data: &std::path::Path) -> Settings {
    Settings { address: "127.0.0.1".into(), listen: "127.0.0.1".into(), port: 0, quic_port: 0, data: data.to_path_buf(), envelope_limit: 4096, ..Settings::default() }
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap()
}

/// One HTTPS request to the relay, trusting only the certificate with this fingerprint. Gives the status and the
/// JSON that came back.
async fn call(running: &Running, fp: &str, method: &str, path: &str, pass: Option<&str>, body: Option<Value>) -> Result<(u16, Value), String> {
    let addr = running.local_addr;
    let tcp = tokio::net::TcpStream::connect(addr).await.map_err(|e| e.to_string())?;
    let connector = tokio_rustls::TlsConnector::from(Arc::new(certs::pinned_client_config(fp)));
    let name = rustls::pki_types::ServerName::try_from("127.0.0.1").unwrap();
    let tls = connector.connect(name, tcp).await.map_err(|e| format!("TLS: {e}"))?;
    let (mut sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(tls)).await.map_err(|e| e.to_string())?;
    tokio::spawn(connection);
    let mut request = http::Request::builder().method(method).uri(path).header("host", format!("127.0.0.1:{}", addr.port()));
    if let Some(pass) = pass {
        request = request.header("authorization", format!("Bearer {pass}"));
    }
    let body = body.map(|b| b.to_string()).unwrap_or_default();
    let response = sender.send_request(request.body(Full::new(Bytes::from(body))).unwrap()).await.map_err(|e| e.to_string())?;
    let status = response.status().as_u16();
    let bytes = response.into_body().collect().await.map_err(|e| e.to_string())?.to_bytes();
    Ok((status, serde_json::from_slice(&bytes).unwrap_or(Value::Null)))
}

fn envelope(seq: u64, text: &str) -> Value {
    json!({ "seq": seq, "time": 1_796_824_923_000u64 + seq, "text": text })
}

fn texts(collected: &Value) -> Vec<String> {
    collected["items"].as_array().unwrap().iter().map(|i| format!("{}:{}", i["place"].as_str().unwrap(), i["text"].as_str().unwrap())).collect()
}

#[test]
fn the_mailbox_works_end_to_end() {
    let data = temp("mailbox");
    let server = Server::start(settings(&data)).unwrap();
    let running = server.running().clone();
    let fp = running.fingerprint.clone().unwrap();
    let mut passes = Passes::load(&data).unwrap();
    // Passes made while it runs work at once.
    let jolyon = passes.make("Jolyon").unwrap();
    let pavel = passes.make("Pavel").unwrap();
    let rt = runtime();
    rt.block_on(async {
        let (j, p) = (Some(jolyon.as_str()), Some(pavel.as_str()));
        // hello says what it is, and where its iroh relay is: as the caller reached it.
        let (status, hello) = call(&running, &fp, "GET", "/limoniter/v1/hello", j, None).await.unwrap();
        assert_eq!(status, 200);
        assert_eq!(hello["version"], crate::VERSION);
        assert_eq!(hello["iroh_relay"], format!("https://127.0.0.1:{}", running.local_addr.port()));
        assert_eq!((hello["limits"]["envelope"].as_u64(), hello["limits"]["days"].as_u64(), hello["name"].as_str()), (Some(4096), Some(14), Some("Jolyon")));

        // A wrong pass, or none, is refused with a message ready to show.
        for pass in [None, Some("not-a-pass")] {
            let (status, refused) = call(&running, &fp, "GET", "/limoniter/v1/hello", pass, None).await.unwrap();
            assert_eq!((status, refused["error"].as_str()), (401, Some("bad_pass")));
            assert!(refused["message"].as_str().unwrap().contains("revoked"));
        }

        // Joins, presence and posts, collected in order.
        assert_eq!(call(&running, &fp, "PUT", "/limoniter/v1/join/team0001/aaaa", j, Some(envelope(1, "join-a"))).await.unwrap().0, 200);
        assert_eq!(call(&running, &fp, "PUT", "/limoniter/v1/presence/team0001/aaaa", j, Some(envelope(2, "here-a"))).await.unwrap().0, 200);
        let (status, posted) = call(&running, &fp, "POST", "/limoniter/v1/post/team0001/aaaa", j, Some(envelope(3, "hello"))).await.unwrap();
        assert_eq!((status, posted["cursor"].as_str()), (200, Some("3")));
        let (_, all) = call(&running, &fp, "GET", "/limoniter/v1/collect/team0001?after=0", p, None).await.unwrap();
        assert_eq!(texts(&all), ["aaaa:join-a", "aaaa:here-a", "aaaa:hello"]);
        assert_eq!(all["cursor"], "3", "the cursor is a string of digits");

        // Only the latest presence is kept; the join stays.
        call(&running, &fp, "PUT", "/limoniter/v1/presence/team0001/aaaa", j, Some(envelope(4, "away-a"))).await.unwrap();
        let (_, all) = call(&running, &fp, "GET", "/limoniter/v1/collect/team0001", p, None).await.unwrap();
        assert_eq!(texts(&all), ["aaaa:join-a", "aaaa:hello", "aaaa:away-a"]);

        // A long poll: waiting from the latest cursor, it answers as soon as something comes.
        let cursor = all["cursor"].as_str().unwrap().to_string();
        let started = Instant::now();
        let waiting = {
            let (running, fp, jolyon, cursor) = (running.clone(), fp.clone(), jolyon.clone(), cursor.clone());
            tokio::spawn(async move { call(&running, &fp, "GET", &format!("/limoniter/v1/collect/team0001?after={cursor}&wait=20"), Some(&jolyon), None).await })
        };
        tokio::time::sleep(Duration::from_millis(400)).await;
        assert_eq!(call(&running, &fp, "POST", "/limoniter/v1/post/team0001/bbbb", p, Some(envelope(1, "from-pavel"))).await.unwrap().0, 200);
        let (status, news) = waiting.await.unwrap().unwrap();
        assert_eq!((status, texts(&news)), (200, vec!["bbbb:from-pavel".to_string()]));
        let took = started.elapsed();
        assert!(took >= Duration::from_millis(350) && took < Duration::from_secs(5), "answered when the post came, after {took:?}");
        // With nothing new, it waits as long as it was asked, and gives the same cursor back.
        let cursor = news["cursor"].as_str().unwrap().to_string();
        let started = Instant::now();
        let (_, nothing) = call(&running, &fp, "GET", &format!("/limoniter/v1/collect/team0001?after={cursor}&wait=1"), j, None).await.unwrap();
        assert!(texts(&nothing).is_empty() && nothing["cursor"] == cursor.as_str());
        assert!(started.elapsed() >= Duration::from_millis(900));

        // Posting as someone else is refused, both ways round.
        let (status, refused) = call(&running, &fp, "POST", "/limoniter/v1/post/team0001/bbbb", j, Some(envelope(5, "pretending"))).await.unwrap();
        assert_eq!((status, refused["error"].as_str()), (403, Some("not_yours")));
        let (status, _) = call(&running, &fp, "POST", "/limoniter/v1/post/team0001/cccc", j, Some(envelope(5, "a second me"))).await.unwrap();
        assert_eq!(status, 403);
        // In another team the same pass can be someone else.
        assert_eq!(call(&running, &fp, "POST", "/limoniter/v1/post/team0002/cccc", j, Some(envelope(1, "other team"))).await.unwrap().0, 200);

        // Too large.
        let (status, refused) = call(&running, &fp, "POST", "/limoniter/v1/post/team0001/aaaa", j, Some(envelope(6, &"x".repeat(5000)))).await.unwrap();
        assert_eq!((status, refused["error"].as_str()), (413, Some("too_large")));
        assert!(refused["message"].as_str().unwrap().contains("4 KB"));
        // Not an envelope, an id that isn't one, and nothing there.
        assert_eq!(call(&running, &fp, "POST", "/limoniter/v1/post/team0001/aaaa", j, Some(json!({ "nonsense": 1 }))).await.unwrap().0, 400);
        assert_eq!(call(&running, &fp, "POST", "/limoniter/v1/post/team..01/aaaa", j, Some(envelope(7, "x"))).await.unwrap().0, 400);
        assert_eq!(call(&running, &fp, "GET", "/limoniter/v1/nothing", j, None).await.unwrap().0, 404);
        assert_eq!(call(&running, &fp, "GET", "/limoniter/v1/post/team0001/aaaa", j, None).await.unwrap().0, 405);

        // A pass revoked while it runs stops working at once.
        Passes::load(&data).unwrap().revoke("Pavel").unwrap();
        assert_eq!(call(&running, &fp, "GET", "/limoniter/v1/hello", p, None).await.unwrap().0, 401);
    });
    // Its status is written for the status command.
    let mut status = server.status();
    for _ in 0..200 {
        if status.passes == 1 && status.mailbox.teams == 2 {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
        status = server.status();
    }
    assert!(status.running && status.passes == 1 && status.mailbox.teams == 2, "{status:?}");
    assert!(status.online.iter().any(|e| e.name == "Jolyon"));
    drop(server);
    let _ = std::fs::remove_dir_all(data);
}

#[test]
fn envelopes_expire_and_the_rest_survive_a_restart() {
    let data = temp("expiry");
    let pass = Passes::load(&data).unwrap().make("Jolyon").unwrap();
    let server = Server::start(settings(&data)).unwrap();
    let running = server.running().clone();
    let fp = running.fingerprint.clone().unwrap();
    let rt = runtime();
    rt.block_on(async {
        call(&running, &fp, "PUT", "/limoniter/v1/join/team0001/aaaa", Some(&pass), Some(envelope(1, "join"))).await.unwrap();
        call(&running, &fp, "POST", "/limoniter/v1/post/team0001/aaaa", Some(&pass), Some(envelope(2, "old news"))).await.unwrap();
    });
    drop(server);
    // Started again with everything older than no days at all expiring: the post goes, the join stays.
    std::thread::sleep(Duration::from_millis(1100));
    let server = Server::start(Settings { days: 0, ..settings(&data) }).unwrap();
    let running = server.running().clone();
    assert_eq!(running.fingerprint.as_deref(), Some(fp.as_str()), "the same certificate");
    rt.block_on(async {
        let (_, all) = call(&running, &fp, "GET", "/limoniter/v1/collect/team0001", Some(&pass), None).await.unwrap();
        assert_eq!(texts(&all), ["aaaa:join"]);
        assert_eq!(all["cursor"], "2", "cursors carry on");
    });
    drop(server);
    let _ = std::fs::remove_dir_all(data);
}

#[test]
fn the_fingerprint_is_the_certificates_and_nothing_else_is_trusted() {
    let data = temp("fingerprint");
    let pass = Passes::load(&data).unwrap().make("Jolyon").unwrap();
    let server = Server::start(settings(&data)).unwrap();
    let running = server.running().clone();
    let fp = running.fingerprint.clone().unwrap();
    assert_eq!(certs::kept_fingerprint(&data).as_deref(), Some(fp.as_str()), "the kept certificate's");
    // The pass link carries it.
    let link = running.link(&pass);
    assert_eq!(crate::PassLink::parse(&link.to_string()).unwrap().fp.as_deref(), Some(fp.as_str()));
    let rt = runtime();
    rt.block_on(async {
        // Pinned to its fingerprint, the handshake works; to any other, it fails before anything is sent.
        assert_eq!(call(&running, &fp, "GET", "/limoniter/v1/hello", Some(&pass), None).await.unwrap().0, 200);
        let wrong = format!("{}{}", if fp.starts_with('0') { "1" } else { "0" }, &fp[1..]);
        let refused = call(&running, &wrong, "GET", "/limoniter/v1/hello", Some(&pass), None).await.unwrap_err();
        assert!(refused.starts_with("TLS"), "{refused}");
        // And the certificate the server sends is exactly the one whose fingerprint is kept.
        let tcp = tokio::net::TcpStream::connect(running.local_addr).await.unwrap();
        let tls = tokio_rustls::TlsConnector::from(Arc::new(certs::pinned_client_config(&fp))).connect(rustls::pki_types::ServerName::try_from("localhost").unwrap(), tcp).await.unwrap();
        let sent = tls.get_ref().1.peer_certificates().unwrap()[0].clone();
        assert_eq!(certs::fingerprint(sent.as_ref()), fp);
    });
    drop(server);
    let _ = std::fs::remove_dir_all(data);
}

#[test]
fn the_iroh_relay_answers_a_pass_and_refuses_anyone_without() {
    let data = temp("iroh");
    let pass = Passes::load(&data).unwrap().make("Jolyon").unwrap();
    let server = Server::start(settings(&data)).unwrap();
    let running = server.running().clone();
    let fp = running.fingerprint.clone().unwrap();
    let url: iroh_base::RelayUrl = format!("https://127.0.0.1:{}", running.local_addr.port()).parse().unwrap();
    let rt = runtime();
    rt.block_on(async {
        let client = |token: Option<&str>, seed: u8| {
            let mut builder = iroh_relay::client::ClientBuilder::new(url.clone(), iroh_base::SecretKey::from_bytes(&[seed; 32]), iroh_dns::dns::DnsResolver::new()).tls_client_config(certs::pinned_client_config(&fp));
            if let Some(token) = token {
                builder = builder.auth_token(token);
            }
            builder
        };
        let connected = tokio::time::timeout(Duration::from_secs(10), client(Some(&pass), 1).connect()).await.unwrap();
        assert!(connected.is_ok(), "with a pass: {:?}", connected.err());
        // The relay's probe answers anyone, as iroh's does.
        assert_eq!(call(&running, &fp, "GET", "/ping", None, None).await.unwrap().0, 200);
        let refused = tokio::time::timeout(Duration::from_secs(10), client(None, 2).connect()).await.unwrap();
        assert!(refused.is_err(), "without a pass");
        let refused = tokio::time::timeout(Duration::from_secs(10), client(Some("not-a-pass"), 3).connect()).await.unwrap();
        assert!(refused.is_err(), "with a wrong pass");
        // It counts as someone online, with a direct link.
        tokio::time::sleep(Duration::from_millis(2500)).await;
        let status = server.status();
        assert!(status.online.iter().any(|e| e.name == "Jolyon" && e.direct == 1), "{status:?}");
        drop(connected);
    });
    drop(server);
    let _ = std::fs::remove_dir_all(data);
}

#[test]
fn the_qr_code_encoder_is_limoniters_own() {
    // The encoder is shared with Limoniter (src/qr_code.rs); its own tests run here too. This one checks the link
    // fits a code small enough for a terminal.
    let link = format!("limoniter-relay://203.0.113.7:7457/?pass={}&fp={}", "k".repeat(32), "4f1a".repeat(16));
    let qr = crate::qr_code::encode(link.as_bytes(), crate::qr_code::Ecc::M, 1, None).unwrap();
    assert!(qr.size() <= 57, "{} modules", qr.size());
}
