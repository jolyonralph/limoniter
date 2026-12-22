use super::*;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

/// What a fake server was asked.
#[derive(Clone, Debug, Default)]
pub struct Asked {
    pub line: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl Asked {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
}

/// A server on this computer that gives each connection the next reply (a status and a body), and keeps what it
/// was asked. No test reaches the network or a real model.
pub fn serve(replies: Vec<(u16, String)>) -> (String, Arc<Mutex<Vec<Asked>>>, std::thread::JoinHandle<()>) {
    let replies = Mutex::new(replies.into_iter());
    let count = replies.lock().unwrap().len();
    serve_with(count, move |_| replies.lock().unwrap().next().unwrap_or((500, String::new())))
}

/// The same, where each reply is chosen by what was asked: for requests that can arrive in either order.
pub fn serve_with(count: usize, answer: impl Fn(&Asked) -> (u16, String) + Send + 'static) -> (String, Arc<Mutex<Vec<Asked>>>, std::thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    let asked = Arc::new(Mutex::new(Vec::new()));
    let kept = asked.clone();
    let handle = std::thread::spawn(move || {
        for _ in 0..count {
            let Ok((mut stream, _)) = listener.accept() else { return };
            let mut raw = Vec::new();
            let mut chunk = [0u8; 4096];
            let (head_end, length) = loop {
                let got = stream.read(&mut chunk).unwrap_or(0);
                if got == 0 {
                    break (raw.len(), 0);
                }
                raw.extend_from_slice(&chunk[..got]);
                if let Some(at) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                    let head = String::from_utf8_lossy(&raw[..at]).to_lowercase();
                    let length = head.lines().find_map(|l| l.strip_prefix("content-length:")).and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(0);
                    break (at + 4, length);
                }
            };
            while raw.len() < head_end + length {
                let got = stream.read(&mut chunk).unwrap_or(0);
                if got == 0 {
                    break;
                }
                raw.extend_from_slice(&chunk[..got]);
            }
            let head = String::from_utf8_lossy(&raw[..head_end.min(raw.len())]).to_string();
            let mut lines = head.lines();
            let line = lines.next().unwrap_or("").to_string();
            let headers = lines.filter_map(|l| l.split_once(':')).map(|(n, v)| (n.trim().to_string(), v.trim().to_string())).collect();
            let body_text = String::from_utf8_lossy(&raw[head_end.min(raw.len())..]).to_string();
            let this = Asked { line, headers, body: body_text };
            let (status, body) = answer(&this);
            kept.lock().unwrap().push(this);
            let reply = format!("HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            let _ = stream.write_all(reply.as_bytes());
        }
    });
    (url, asked, handle)
}

fn ctx() -> Context {
    Context { name: "main.rs".into(), language: "Rust".into(), before: "fn main() {\n    let x = ".into(), after: "\n}\n".into(), tabs: vec!["lib.rs".into()] }
}

fn local(kind: LocalKind, url: &str) -> Config {
    Config { enabled: true, local_kind: kind, local_url: url.to_string(), local_model: "qwen2.5-coder:1.5b".into(), ..Config::default() }
}

#[test]
fn the_choices_are_kept_in_text_and_read_back() {
    let mut config = Config { enabled: true, source: Source::OpenAi, delay_ms: 400, openai_url: "https://proxy.example/v1".into(), openai_model: "m".into(), next_edit: false, ..Config::default() };
    config.off_languages = vec!["Rust".into(), "C++".into()];
    config.off_projects = vec!["/home/me/work".into()];
    let text = config.to_text();
    assert!(!text.to_lowercase().contains("key"), "no key is ever written to the choices: {text}");
    assert_eq!(Config::from_text(&text), config);
    // Off until switched on, and a damaged line is skipped.
    assert!(!Config::default().enabled);
    assert_eq!(Config::from_text("delay_ms=banana\nsource=elsewhere\n???\n"), Config::default());
    assert_eq!(Config::from_text("delay_ms=1\n").delay_ms, 50, "kept in range");
}

#[test]
fn it_says_where_the_code_goes() {
    let mut config = Config::default();
    assert!(config.destination().contains("127.0.0.1:11434") && config.destination().contains("goes no further"));
    config.source = Source::Anthropic;
    assert!(config.destination().contains("api.anthropic.com") && config.destination().contains("internet"));
    config.source = Source::OpenAi;
    assert!(config.destination().contains("address first"));
    config.openai_url = "https://api.groq.com/openai/v1".into();
    assert!(config.destination().contains("api.groq.com"));
}

#[test]
fn ollama_is_asked_with_the_text_either_side_and_nothing_streamed() {
    let (url, asked, server) = serve(vec![(200, r#"{"response":"vec![1, 2];","prompt_eval_count":30,"eval_count":6}"#.into())]);
    let answer = complete(&local(LocalKind::Ollama, &url), &ctx(), None).unwrap();
    server.join().unwrap();
    assert_eq!(answer, Answer { text: "vec![1, 2];".into(), input_tokens: 30, output_tokens: 6 });
    let asked = asked.lock().unwrap()[0].clone();
    assert!(asked.line.starts_with("POST /api/generate "), "{}", asked.line);
    let body: Value = serde_json::from_str(&asked.body).unwrap();
    assert_eq!(body["model"], "qwen2.5-coder:1.5b");
    assert_eq!(body["prompt"], "fn main() {\n    let x = ");
    assert_eq!(body["suffix"], "\n}\n");
    assert_eq!(body["stream"], false);
}

#[test]
fn llama_cpp_and_lm_studio_are_asked_their_own_ways() {
    let (url, asked, server) = serve(vec![(200, r#"{"content":"42;","tokens_evaluated":9,"tokens_predicted":2}"#.into())]);
    let answer = complete(&local(LocalKind::LlamaCpp, &url), &ctx(), None).unwrap();
    server.join().unwrap();
    assert_eq!(answer.text, "42;");
    let asked = asked.lock().unwrap()[0].clone();
    assert!(asked.line.starts_with("POST /infill "));
    let body: Value = serde_json::from_str(&asked.body).unwrap();
    assert_eq!((body["input_prefix"].as_str().unwrap(), body["input_suffix"].as_str().unwrap()), ("fn main() {\n    let x = ", "\n}\n"));

    let (url, asked, server) = serve(vec![(200, r#"{"choices":[{"text":"7;"}],"usage":{"prompt_tokens":5,"completion_tokens":1}}"#.into())]);
    let answer = complete(&local(LocalKind::LmStudio, &format!("{url}/v1")), &ctx(), None).unwrap();
    server.join().unwrap();
    assert_eq!((answer.text.as_str(), answer.input_tokens), ("7;", 5));
    let asked = asked.lock().unwrap()[0].clone();
    assert!(asked.line.starts_with("POST /v1/completions "), "an address already ending in /v1 doesn't get a second: {}", asked.line);
    assert_eq!(serde_json::from_str::<Value>(&asked.body).unwrap()["suffix"], "\n}\n");
}

#[test]
fn anthropic_is_asked_as_haiku_with_the_key_in_a_header_only() {
    let (url, asked, server) = serve(vec![(200, r#"{"content":[{"type":"text","text":"vec![];"}],"usage":{"input_tokens":120,"output_tokens":4}}"#.into())]);
    let config = Config { source: Source::Anthropic, anthropic_url: url, ..Config::default() };
    let answer = complete(&config, &ctx(), Some("sk-test-123")).unwrap();
    server.join().unwrap();
    assert_eq!(answer, Answer { text: "vec![];".into(), input_tokens: 120, output_tokens: 4 });
    let asked = asked.lock().unwrap()[0].clone();
    assert!(asked.line.starts_with("POST /v1/messages "), "{}", asked.line);
    assert_eq!(asked.header("x-api-key"), Some("sk-test-123"));
    assert_eq!(asked.header("anthropic-version"), Some("2023-06-01"));
    assert!(!asked.body.contains("sk-test-123"), "the key isn't in the body");
    let body: Value = serde_json::from_str(&asked.body).unwrap();
    assert_eq!(body["model"], "claude-haiku-5-5");
    assert_eq!(body["thinking"]["type"], "disabled");
    assert_eq!(body["output_config"]["effort"], "low");
    assert!(body.get("temperature").is_none(), "Haiku 5.5 takes no sampling settings");
    let message = body["messages"][0]["content"].as_str().unwrap();
    assert!(message.contains("let x = <CURSOR>\n}") && message.contains("main.rs") && message.contains("lib.rs"));
    assert_eq!(body["messages"].as_array().unwrap().len(), 1, "no prefilled reply");
}

#[test]
fn a_server_with_no_suffix_is_asked_as_a_chat_and_remembered() {
    let (url, asked, server) = serve(vec![(404, r#"{"error":{"message":"no such route"}}"#.into()), (200, r#"{"choices":[{"message":{"content":"1;"}}]}"#.into()), (200, r#"{"choices":[{"message":{"content":"2;"}}]}"#.into())]);
    let config = Config { source: Source::OpenAi, openai_url: format!("{url}/v1"), openai_model: "codestral".into(), ..Config::default() };
    assert_eq!(complete(&config, &ctx(), Some("k-1")).unwrap().text, "1;");
    // The second time it goes straight to chat.
    assert_eq!(complete(&config, &ctx(), Some("k-1")).unwrap().text, "2;");
    server.join().unwrap();
    let asked = asked.lock().unwrap().clone();
    assert!(asked[0].line.contains("/v1/completions") && asked[1].line.contains("/v1/chat/completions") && asked[2].line.contains("/v1/chat/completions"), "{:?}", asked.iter().map(|a| a.line.clone()).collect::<Vec<_>>());
    assert_eq!(asked[0].header("authorization"), Some("Bearer k-1"));
    let chat: Value = serde_json::from_str(&asked[1].body).unwrap();
    assert_eq!(chat["messages"][0]["role"], "system");
    assert!(chat["messages"][1]["content"].as_str().unwrap().contains("<CURSOR>"));
}

#[test]
fn answers_that_say_no_are_told_apart() {
    let (url, _, server) = serve(vec![(401, r#"{"error":{"message":"bad key"}}"#.into()), (429, "{}".into()), (500, "oops".into()), (200, "not json".into())]);
    let config = Config { source: Source::Anthropic, anthropic_url: url, ..Config::default() };
    let why = |r: Result<Answer, Failure>| r.unwrap_err().why;
    assert_eq!(why(complete(&config, &ctx(), Some("k"))), Why::BadKey);
    assert_eq!(why(complete(&config, &ctx(), Some("k"))), Why::RateLimit);
    assert_eq!(why(complete(&config, &ctx(), Some("k"))), Why::Refused);
    assert_eq!(why(complete(&config, &ctx(), Some("k"))), Why::Refused);
    server.join().unwrap();
    // Nobody home.
    let closed = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://127.0.0.1:{}", closed.local_addr().unwrap().port());
    drop(closed);
    let failure = complete(&local(LocalKind::Ollama, &address), &ctx(), None).unwrap_err();
    assert_eq!(failure.why, Why::NoServer);
    assert!(failure.explain().contains("127.0.0.1"));
}

#[test]
fn a_server_that_never_answers_is_given_up_on() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    let held = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        std::thread::sleep(Duration::from_millis(900));
        drop(stream);
    });
    let began = std::time::Instant::now();
    let failure = complete_within(&local(LocalKind::Ollama, &address), &ctx(), None, Duration::from_millis(250)).unwrap_err();
    assert_eq!(failure.why, Why::NoServer);
    assert!(began.elapsed() < Duration::from_millis(800));
    held.join().unwrap();
}

#[test]
fn a_reply_with_no_text_is_an_empty_answer_not_a_failure() {
    assert_eq!(read_reply(Reply::Messages, r#"{"content":[]}"#).unwrap().text, "");
    assert!(read_reply(Reply::Ollama, r#"{"nothing":1}"#).is_err());
}

#[test]
fn what_a_model_wrote_is_tidied_before_it_is_shown() {
    let at = |before: &str, after: &str| Context { before: before.into(), after: after.into(), ..Context::default() };
    // A code fence around it.
    assert_eq!(clean("```rust\nlet y = 2;\n```", &at("", "")), Some("let y = 2;".into()));
    // Repeating what was typed on the line.
    assert_eq!(clean("let x = 5;", &at("    let x = ", "")), Some("5;".into()));
    // Ending with what is already after the cursor.
    assert_eq!(clean("foo(1, 2);\n}", &at("    ", "\n}\n")), Some("foo(1, 2);".into()));
    assert_eq!(clean("a, b)", &at("f(", ")")), Some("a, b".into()));
    // Nothing worth showing.
    assert_eq!(clean("  \n ", &at("", "")), None);
    assert_eq!(clean("", &at("", "")), None);
    assert_eq!(clean("x\r\ny", &at("", "")), Some("x\ny".into()), "line endings are the file's own: one kind");
}

#[test]
fn ctrl_right_takes_a_word_at_a_time() {
    assert_eq!(&"foo_bar(baz)"[..next_word("foo_bar(baz)")], "foo_bar");
    assert_eq!(&" + 1;"[..next_word(" + 1;")], " +");
    assert_eq!(&"(x)"[..next_word("(x)")], "(");
    assert_eq!(next_word(""), 0);
    assert_eq!(next_word("   "), 3);
    let text = "héllo wörld";
    assert_eq!(&text[..next_word(text)], "héllo");
}

#[test]
fn files_that_hold_secrets_are_known_by_their_names() {
    for name in [".env", ".env.local", "prod.env", "server.pem", "id_rsa", "id_ed25519.pub", "keys.kdbx", "credentials.json", ".npmrc", "cert.p12", "Secrets.yaml"] {
        assert!(looks_secret(name), "{name}");
    }
    for name in ["main.rs", "environment.rs", "keyboard.rs", "README.md", "secretary.txt", "monkey.py"] {
        assert!(!looks_secret(name), "{name}");
    }
}

#[test]
fn text_is_cut_to_what_may_be_sent_at_a_line_break() {
    let text = "aaaa\nbbbb\ncccc\n";
    assert_eq!(cut_before(text, 100), text);
    assert_eq!(cut_before(text, 7), "cccc\n");
    assert_eq!(cut_after(text, 7), "aaaa\n");
    assert_eq!(cut_after("no breaks here", 5), "no br");
    // Never in the middle of a character.
    assert_eq!(cut_before("ééé", 3), "é");
}

#[test]
fn the_same_spot_is_remembered_and_the_memory_is_kept_small() {
    let config = Config::default();
    let one = ctx();
    let mut other = ctx();
    other.before.push('y');
    assert_eq!(cache_key(&config, &one), cache_key(&config, &one));
    assert_ne!(cache_key(&config, &one), cache_key(&config, &other));
    let mut cache = Cache::default();
    cache.put(1, Some("x".into()));
    cache.put(2, None);
    assert_eq!(cache.get(1), Some(Some("x".into())));
    assert_eq!(cache.get(2), Some(None), "that nothing fits is remembered too");
    for key in 10..10 + CACHE_SIZE as u64 + 5 {
        cache.put(key, None);
    }
    assert_eq!(cache.get(1), None);
}

#[test]
fn local_servers_are_found_and_their_models_listed() {
    let (url, _, server) = serve(vec![(200, r#"{"models":[{"name":"llama3:8b"},{"name":"qwen2.5-coder:1.5b"}]}"#.into())]);
    let models = models_at(LocalKind::Ollama, &url, Duration::from_millis(500)).unwrap();
    server.join().unwrap();
    assert_eq!(models, ["llama3:8b", "qwen2.5-coder:1.5b"]);
    assert_eq!(best_model(&models).as_deref(), Some("qwen2.5-coder:1.5b"), "a code model is preferred");
    let (url, asked, server) = serve(vec![(200, r#"{"data":[{"id":"some-model"}]}"#.into())]);
    assert_eq!(models_at(LocalKind::LmStudio, &url, Duration::from_millis(500)).unwrap(), ["some-model"]);
    server.join().unwrap();
    assert!(asked.lock().unwrap()[0].line.starts_with("GET /v1/models "));
    assert_eq!(best_model(&["a".to_string(), "b".to_string()]).as_deref(), Some("a"));
    assert_eq!(best_model(&[]), None);
    // Nothing there.
    let closed = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://127.0.0.1:{}", closed.local_addr().unwrap().port());
    drop(closed);
    assert_eq!(models_at(LocalKind::Ollama, &address, Duration::from_millis(300)), None);
}

#[test]
fn keys_are_kept_apart_per_source_and_removed_on_request() {
    assert_eq!(key_for(Source::Local), None);
    set_key(Source::Anthropic, "  sk-a  ").unwrap();
    set_key(Source::OpenAi, "sk-o").unwrap();
    assert_eq!(key_for(Source::Anthropic).as_deref(), Some("sk-a"));
    assert_eq!(key_for(Source::OpenAi).as_deref(), Some("sk-o"));
    assert!(Config { source: Source::Anthropic, ..Config::default() }.ready().is_ok());
    set_key(Source::Anthropic, "").unwrap();
    assert_eq!(key_for(Source::Anthropic), None);
    assert!(Config { source: Source::Anthropic, ..Config::default() }.ready().is_err());
    set_key(Source::OpenAi, "").unwrap();
}

#[test]
fn tokens_used_are_counted_for_the_day_with_a_cost_for_haiku() {
    let before = usage_today();
    add_usage(1_000_000, 100_000);
    let after = usage_today();
    assert_eq!((after.input - before.input, after.output - before.output), (1_000_000, 100_000));
    let words = usage_words(&Config { source: Source::Anthropic, ..Config::default() });
    assert!(words.contains("tokens in") && words.contains('$'), "{words}");
    assert!(!usage_words(&Config::default()).contains('$'), "a local model costs nothing");
}

#[test]
fn the_context_is_cut_and_the_project_is_found() {
    let dir = std::env::temp_dir().join(format!("ghost-project-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    std::fs::create_dir_all(dir.join("src")).unwrap();
    assert_eq!(project_of(&dir.join("src/main.rs")), Some(dir.clone()));
    let loose = std::env::temp_dir().join(format!("ghost-loose-{}", std::process::id()));
    std::fs::create_dir_all(&loose).unwrap();
    assert_eq!(project_of(&loose.join("a.txt")), Some(loose.clone()));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&loose);
}
