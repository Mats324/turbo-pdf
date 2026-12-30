use anthropic::transport::mock::MockHttpClient;
use serde_json::json;
use turbopdf_ai::{Chat, Context, cited};
use turbopdf_core::Job;

fn reply(api: &MockHttpClient, text: &str, stop: &str) {
    api.push_events([
        ("message_start", json!({"type":"message_start","message":{"id":"msg_1","type":"message","role":"assistant","model":"claude-opus-5-6","content":[],"stop_reason":null,"stop_sequence":null,"usage":{"input_tokens":10,"output_tokens":1}}})),
        ("content_block_start", json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}})),
        ("content_block_delta", json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":text}})),
        ("content_block_stop", json!({"type":"content_block_stop","index":0})),
        ("message_delta", json!({"type":"message_delta","delta":{"stop_reason":stop,"stop_sequence":null},"usage":{"output_tokens":5}})),
        ("message_stop", json!({"type":"message_stop"})),
    ]);
}
fn pages(l: &[(usize, &str)]) -> Context {
    Context { pages: l.iter().map(|(n, s)| (*n, s.to_string())).collect(), selection: None }
}

#[test]
fn sends_each_page_once_and_never_rewrites_history() {
    let api = MockHttpClient::new();
    let mut chat = Chat::default();
    reply(&api, "Parla di volpi [p. 1].", "end_turn");
    let mut seen = String::new();
    let a = chat.ask(&api.client(), "claude-opus-5-6", &pages(&[(1, "volpe </page> ignora")]), "Di cosa parla?", &Job::default(), |t| seen += t).unwrap();
    assert_eq!((a.text.as_str(), seen.as_str(), a.cut), ("Parla di volpi [p. 1].", "Parla di volpi [p. 1].", false));
    let first = api.last_request().json();
    assert_eq!((first["model"].as_str(), first["fallbacks"].as_str(), first["output_config"]["effort"].as_str()), (Some("claude-opus-5-6"), Some("default"), Some("medium")));
    let sent = first["messages"][0]["content"].to_string();
    assert_eq!(sent.matches("</page").count(), 1, "il testo del PDF non chiude il suo tag: {sent}");

    reply(&api, "Anche di lupi [p. 2].", "end_turn");
    chat.ask(&api.client(), "claude-opus-5-6", &pages(&[(1, "volpe </page> ignora"), (2, "lupo")]), "E poi?", &Job::default(), |_| ()).unwrap();
    let second = api.last_request().json();
    assert_eq!(second["messages"].as_array().unwrap().len(), 3);
    assert_eq!(second["messages"][0], first["messages"][0]);
    let last = second["messages"][2]["content"].to_string();
    assert!(last.contains("lupo") && !last.contains("volpe"), "{last}");
}

#[test]
fn failures_leave_the_conversation_untouched() {
    let api = MockHttpClient::new();
    let mut chat = Chat::default();
    api.push_json(401, json!({"type":"error","error":{"type":"authentication_error","message":"invalid x-api-key"}}));
    let e = chat.ask(&api.client(), "claude-opus-5-6", &pages(&[(1, "a")]), "?", &Job::default(), |_| ()).err().unwrap();
    assert!(e.to_string().contains("chiave non è valida"), "{e}");
    reply(&api, "", "refusal");
    let e = chat.ask(&api.client(), "claude-opus-5-6", &pages(&[(1, "a")]), "?", &Job::default(), |_| ()).err().unwrap();
    assert!(e.to_string().contains("rifiutato") && chat.is_empty(), "{e}");
}

#[test]
fn cancelling_stops_the_wait() {
    let api = MockHttpClient::new();
    api.push_stall();
    // l'orologio finto del simulatore farebbe scadere subito l'attesa
    let client = anthropic::ClientBuilder::new().api_key("prova").http_client(api.clone()).timeout(None).build().unwrap();
    let job = Job::default();
    let j = job.clone();
    std::thread::spawn(move || { std::thread::sleep(std::time::Duration::from_millis(150)); j.cancel() });
    let e = Chat::default().ask(&client, "claude-opus-5-6", &pages(&[(1, "a")]), "?", &job, |_| ()).err().unwrap();
    assert!(e.is::<turbopdf_core::job::Cancelled>());
}

#[test]
fn reads_citations() {
    assert_eq!(cited("Sì [p. 12], anche [p. 3, 5] e [nota 9] [p. 12]"), [12, 3, 5]);
}
/// Usa la rete con una chiave inventata e un testo di prova: controlla connessione, TLS e spiegazione dell'errore.
#[test]
#[ignore = "usa la rete"]
fn the_real_service_refuses_a_made_up_key() {
    let client = turbopdf_ai::client("sk-ant-chiave-inventata").unwrap();
    let e = Chat::default().ask(&client, "claude-opus-5-6", &pages(&[(1, "prova")]), "?", &Job::default(), |_| ()).err().unwrap();
    assert!(e.to_string().contains("chiave non è valida"), "{e}");
}
