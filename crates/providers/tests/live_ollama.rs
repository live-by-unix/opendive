//! Live integration test against a running Ollama server.
//!
//! Runs only when `OLLAMA_LIVE=1` is set and http://localhost:11434 responds.
//! Verifies: provider loading, model discovery with real capabilities,
//! streaming chat completion, and vision (image) message support.

use futures_util::StreamExt;
use opendive_common::ProviderConfig;
use opendive_providers::manager::{collect_stream, ProviderManager};
use opendive_providers::messages::{ChatMessage, ChatRequest, MessageContent, Role};

fn ollama_up() -> bool {
    std::net::TcpStream::connect("127.0.0.1:11434").is_ok()
}

#[tokio::test]
async fn ollama_discovery_and_chat() {
    if std::env::var("OLLAMA_LIVE").is_err() || !ollama_up() {
        eprintln!("skipping: set OLLAMA_LIVE=1 with ollama serve running");
        return;
    }

    let mgr = ProviderManager::new();
    let mut cfg = ProviderConfig::presets()
        .into_iter()
        .find(|p| p.id == "ollama")
        .unwrap();
    cfg.enabled = true;
    mgr.load_providers(vec![cfg]);

    let results = mgr.discover_models().await;
    assert_eq!(results.len(), 1);
    let models = results[0].1.as_ref().expect("model discovery failed");
    assert!(!models.is_empty(), "ollama reported no models");

    // Registry populated with capability info.
    let all = mgr.registry.all();
    assert_eq!(all.len(), models.len());
    let first = all.first().unwrap().clone();
    eprintln!(
        "discovered: {} (vision={} tools={})",
        first.id, first.capabilities.vision, first.capabilities.tool_calling
    );

    // Streaming text completion.
    let req = ChatRequest {
        model: first.id.clone(),
        messages: vec![
            ChatMessage::system("You are a test bot. Reply briefly."),
            ChatMessage {
                role: Role::User,
                content: MessageContent::Text("Say the word PONG and nothing else.".into()),
            },
        ],
        max_tokens: Some(32),
        temperature: Some(0.0),
        json_mode: false,
        extra_headers: vec![],
    };
    let mut stream = mgr.chat_stream("ollama", req).expect("chat_stream");
    let mut text = String::new();
    while let Some(chunk) = stream.next().await {
        if let Ok(opendive_providers::messages::StreamChunk::Text(t)) = chunk {
            text.push_str(&t);
        }
    }
    assert!(!text.trim().is_empty(), "empty completion from ollama");
    eprintln!("completion: {}", text.trim());

    // Vision path: send a 1x1 red PNG; the request must not error.
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";
    let vreq = ChatRequest {
        model: first.id.clone(),
        messages: vec![ChatMessage {
            role: Role::User,
            content: MessageContent::Parts(vec![
                opendive_providers::messages::ContentPart::Text {
                    text: "What color is this image? One word.".into(),
                },
                opendive_providers::messages::ContentPart::Image {
                    data: png.into(),
                    mime: "image/png".into(),
                },
            ]),
        }],
        max_tokens: Some(16),
        temperature: Some(0.0),
        json_mode: false,
        extra_headers: vec![],
    };
    let collected = collect_stream(mgr.chat_stream("ollama", vreq).expect("vision stream")).await;
    match collected {
        Ok(t) => eprintln!("vision reply: {}", t.trim()),
        Err(e) => {
            // Non-vision models legitimately reject images; only fail if the
            // model advertised vision.
            if first.capabilities.vision {
                panic!("vision-capable model failed on image input: {e}");
            }
            eprintln!("vision skipped (model lacks vision): {e}");
        }
    }
}
