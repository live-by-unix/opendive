//! Live end-to-end agent test against a running Ollama server.
//!
//! Runs only when `OLLAMA_LIVE=1` is set and http://localhost:11434 responds.
//! Drives a real `AgentRuntime` task: screen capture -> Ollama vision model ->
//! structured action -> finish, exactly as the desktop app does.
//!
//! The instruction is deliberately observational so the test never clicks,
//! types, or otherwise interacts with the machine.

use std::sync::Arc;
use std::time::{Duration, Instant};

use opendive_agent::{AgentEvent, AgentRuntime};
use opendive_common::{AgentLimits, ProviderConfig, VisionSettings};
use opendive_computer_control::ComputerController;
use opendive_history::HistoryStore;
use opendive_memory::MemoryStore;
use opendive_permissions::{PermissionEngine, PermissionPolicy};
use opendive_providers::manager::ProviderManager;
use opendive_takeover::TakeoverMachine;
use opendive_vision::VisionPipeline;

fn ollama_up() -> bool {
    std::net::TcpStream::connect("127.0.0.1:11434").is_ok()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ollama_agent_runs_task_to_completion() {
    if std::env::var("OLLAMA_LIVE").is_err() || !ollama_up() {
        eprintln!("skipping: set OLLAMA_LIVE=1 with ollama serve running");
        return;
    }

    // --- Providers -------------------------------------------------------
    let providers = Arc::new(ProviderManager::new());
    let cfg = ProviderConfig::presets()
        .into_iter()
        .find(|p| p.id == "ollama")
        .expect("ollama preset");
    providers.load_providers(vec![cfg]);
    let discovered = providers.discover_models().await;
    assert_eq!(discovered.len(), 1);
    let models = discovered[0].1.as_ref().expect("model discovery failed");
    assert!(!models.is_empty(), "ollama reported no models");
    let model = models
        .iter()
        .find(|m| m.capabilities.vision)
        .or_else(|| models.first())
        .expect("no models")
        .clone();
    let role = format!("ollama:{}", model.id);
    eprintln!("agent model: {role} (vision={})", model.capabilities.vision);

    // --- Subsystems ------------------------------------------------------
    let vision = Arc::new(VisionPipeline::new(VisionSettings {
        // Disable change detection so repeated identical frames still reach
        // the model; the loop's own repeat-observation guard handles stalls.
        change_detection: false,
        ..VisionSettings::default()
    }));

    // Prove capture works before involving the model (needs Screen Recording
    // permission for the host terminal on macOS).
    match vision.capture_fresh() {
        Ok(Some(f)) => eprintln!("captured frame {}x{}", f.width, f.height),
        Ok(None) => panic!("vision capture returned no frame"),
        Err(e) => panic!("vision capture failed (grant Screen Recording permission): {e}"),
    }

    let controller = Arc::new(ComputerController::new().expect("controller init"));
    let permissions = Arc::new(PermissionEngine::new(PermissionPolicy::default()));
    let takeover = Arc::new(TakeoverMachine::new());
    let history = HistoryStore::open_in_memory().expect("history");
    let memory = MemoryStore::open_in_memory().expect("memory");
    let overlay_state = opendive_overlay::shared_state();
    let limits = AgentLimits {
        max_actions: 4,
        max_seconds: 300,
        ..AgentLimits::default()
    };

    let runtime = Arc::new(
        AgentRuntime::new(
            providers,
            vision,
            controller,
            permissions,
            takeover,
            history,
            memory,
            overlay_state,
            limits,
        )
        .expect("runtime init"),
    );

    let mut events = runtime.subscribe();
    let rt = runtime.clone();
    rt.start_task(
        "Look at the screen and describe what application or window is visible \
         in one short sentence, then finish. Do not click, type, scroll, or \
         open anything — observe only."
            .to_string(),
        role.clone(),
        Some(role),
    );

    // Collect events until the task reaches a terminal state. Approvals are
    // denied so nothing sensitive can run even if the model asks.
    let deadline = Instant::now() + Duration::from_secs(320);
    let mut finished = None;
    let mut saw_preview = false;
    let mut saw_model_output = false;
    while Instant::now() < deadline {
        match tokio::time::timeout(Duration::from_secs(5), events.recv()).await {
            Ok(Ok(AgentEvent::TaskFinished { status, .. })) => {
                finished = Some(status);
                break;
            }
            Ok(Ok(AgentEvent::PreviewFrame { .. })) => saw_preview = true,
            Ok(Ok(AgentEvent::Thinking(_))) => saw_model_output = true,
            Ok(Ok(AgentEvent::ApprovalRequested { id, .. })) => {
                eprintln!("approval requested ({id}) — denying in test");
                rt.respond_approval(&id, false);
            }
            Ok(Ok(AgentEvent::TakeoverRequested { reason })) => {
                eprintln!("takeover requested: {reason} — cancelling in test");
                rt.takeover_cancel();
            }
            Ok(Ok(AgentEvent::Error(e))) => eprintln!("agent error event: {e}"),
            Ok(Ok(AgentEvent::ActionExecuted {
                label,
                success,
                detail,
            })) => {
                eprintln!("action: {label} success={success} {detail}");
                saw_model_output = true;
            }
            Ok(Ok(AgentEvent::Message { content, .. })) => {
                eprintln!("message: {}", &content[..content.len().min(200)]);
            }
            Ok(Ok(AgentEvent::Status(s))) => eprintln!("status: {s:?}"),
            Ok(Ok(_)) => {}
            Ok(Err(_)) => {}
            Err(_) => {
                if finished.is_some() {
                    break;
                }
            }
        }
    }

    let status = finished.expect("agent task did not finish within deadline");
    eprintln!(
        "task finished: status={status} preview_frames={saw_preview} model_output={saw_model_output}"
    );
    assert!(saw_preview, "agent never received a screen frame");
    assert!(saw_model_output, "model produced no output during the task");
    assert_eq!(status, "completed", "agent task ended with: {status}");
}
