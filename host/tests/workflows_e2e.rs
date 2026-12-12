//! Workflow create, save, conflict and a run that does not need an agent.

use serde_json::{Value, json};
use std::time::{Duration, Instant};

fn graph() -> Value {
    let raw = include_str!("fixtures/workflow-graph.json");
    serde_json::from_str(raw).expect("valid JSON")
}

#[tokio::test]
async fn a_manual_run_finishes_and_a_stale_save_conflicts() {
    let host = common::host::Host::start().await;
    let created = host.call("createWorkflow", json!({"title": "Morning"})).await;
    let id = created["workflow"]["id"].as_str().unwrap().to_owned();
    assert_eq!(created["workflow"]["revision"], 1);
    assert_eq!(created["workflow"]["enabled"], true);
    assert!(created["workflow"]["graph"]["nodes"].as_array().unwrap().iter().any(|n| n["kind"] == "trigger"));

    let saved = host.call("saveWorkflowGraph", json!({"id": id, "baseRevision": 1, "graph": graph()})).await;
    assert_eq!(saved["ok"], true);
    let revision = saved["revision"].as_i64().unwrap();

    let stale = host.call("saveWorkflowGraph", json!({"id": id, "baseRevision": 1, "graph": graph()})).await;
    assert_eq!(stale["ok"], false);
    assert_eq!(stale["conflict"], true);
    assert_eq!(stale["workflow"]["revision"], revision);

    let empty = host.call("createWorkflow", json!({"title": "Empty", "graph": {"nodes": [], "edges": []}})).await;
    let empty_id = empty["workflow"]["id"].as_str().unwrap();
    let refused = host.refused("startWorkflowRun", json!({"id": empty_id, "requestId": "empty-1"})).await;
    assert!(refused.contains("Add a trigger first"), "{refused}");

    let run = host.call("startWorkflowRun", json!({"id": id, "requestId": "run-1"})).await;
    let run_id = run["run"]["id"].as_str().unwrap().to_owned();
    let finished = wait_done(&host, &run_id).await;
    assert_eq!(finished["run"]["status"], "done", "{finished}");
    let steps = finished["run"]["steps"].as_array().unwrap();
    assert!(steps.iter().any(|s| s["kind"] == "prompt" && s["status"] == "done"));
    assert!(steps.iter().any(|s| s["kind"] == "output" && s["status"] == "done"));

    let again = host.call("startWorkflowRun", json!({"id": id, "requestId": "run-1"})).await;
    assert_eq!(again["run"]["id"], run_id, "the same request id returns the same run");

    host.call("setWorkflowEnabled", json!({"id": id, "enabled": false})).await;
    let manual = host.call("startWorkflowRun", json!({"id": id, "requestId": "run-2"})).await;
    assert_ne!(manual["run"]["id"], run_id);
    let _ = wait_done(&host, manual["run"]["id"].as_str().unwrap()).await;

    let hello = host.call("hello", json!({})).await;
    assert_eq!(hello["workflows"], true);
}

#[tokio::test]
async fn an_approval_waits_until_someone_decides() {
    let host = common::host::Host::start().await;
    let created = host.call("createWorkflow", json!({"title": "Check"})).await;
    let id = created["workflow"]["id"].as_str().unwrap();
    let graph = json!({
        "nodes": [
            {"id": "t", "kind": "trigger", "at": {"x": 80, "y": 80}, "fields": {"trigger": "manual"}},
            {"id": "a", "kind": "approval", "at": {"x": 480, "y": 80}, "fields": {"question": "Ship it?"}}
        ],
        "edges": [{"id": "t>a:text", "from": "t", "to": "a", "type": "text"}]
    });
    host.call("saveWorkflowGraph", json!({"id": id, "baseRevision": 1, "graph": graph})).await;
    let run = host.call("startWorkflowRun", json!({"id": id, "requestId": "approve-1"})).await;
    let run_id = run["run"]["id"].as_str().unwrap();
    let waiting = wait_status(&host, run_id, "approval").await;
    let step = waiting["run"]["steps"].as_array().unwrap().iter().find(|s| s["kind"] == "approval").unwrap();
    host.call("decideWorkflowStep", json!({"stepId": step["id"], "approved": true})).await;
    let done = wait_done(&host, run_id).await;
    assert_eq!(done["run"]["status"], "done", "{done}");
}

#[tokio::test]
async fn a_late_rejection_leaves_the_run_going() {
    let host = common::host::Host::start().await;
    let created = host.call("createWorkflow", json!({"title": "Twice"})).await;
    let id = created["workflow"]["id"].as_str().unwrap();
    let graph = json!({
        "nodes": [
            {"id": "t", "kind": "trigger", "at": {"x": 80, "y": 80}, "fields": {"trigger": "manual"}},
            {"id": "a", "kind": "approval", "at": {"x": 480, "y": 80}, "fields": {"question": "First?"}},
            {"id": "b", "kind": "approval", "at": {"x": 880, "y": 80}, "fields": {"question": "Second?"}}
        ],
        "edges": [
            {"id": "t>a:text", "from": "t", "to": "a", "type": "text"},
            {"id": "a>b:text", "from": "a", "to": "b", "type": "text"}
        ]
    });
    host.call("saveWorkflowGraph", json!({"id": id, "baseRevision": 1, "graph": graph})).await;
    let run = host.call("startWorkflowRun", json!({"id": id, "requestId": "twice-1"})).await;
    let run_id = run["run"]["id"].as_str().unwrap();
    let waiting = wait_status(&host, run_id, "approval").await;
    let first = waiting["run"]["steps"].as_array().unwrap().iter().find(|s| s["nodeId"] == "a").unwrap()["id"].clone();
    host.call("decideWorkflowStep", json!({"stepId": first, "approved": true})).await;
    let deadline = Instant::now() + Duration::from_secs(10);
    while !host.call("workflowRun", json!({"runId": run_id})).await["run"]["steps"]
        .as_array()
        .unwrap()
        .iter()
        .any(|s| s["nodeId"] == "b" && s["status"] == "approval")
    {
        assert!(Instant::now() < deadline, "the second approval never came");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    host.call("decideWorkflowStep", json!({"stepId": first, "approved": false})).await;
    let after = host.call("workflowRun", json!({"runId": run_id})).await;
    assert_eq!(after["run"]["status"], "approval", "{after}");
}

#[tokio::test]
async fn a_step_run_on_its_own_is_picked_up_after_a_restart() {
    let mut host = common::host::Host::start().await;
    // The agent asks for a permission no one gives, then can't start again: the step is running when the host
    // stops and can only end once the host picks it up again.
    let agent = host.home.join("agent.py");
    std::fs::copy(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fake_agent.py"), &agent).unwrap();
    let bot = host
        .call(
            "createBot",
            json!({"name": "Solo", "backend": "custom", "command": common::python_agent(&agent),
                "cwd": host.home.to_string_lossy(), "connectors": []}),
        )
        .await["bot"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let created = host.call("createWorkflow", json!({"title": "Solo"})).await;
    let id = created["workflow"]["id"].as_str().unwrap();
    let graph = json!({
        "nodes": [{"id": "a", "kind": "agent", "at": {"x": 80, "y": 80}, "fields": {"botId": bot, "task": "go"}}],
        "edges": []
    });
    host.call("saveWorkflowGraph", json!({"id": id, "baseRevision": 1, "graph": graph})).await;
    let step = host.call("runWorkflowStep", json!({"id": id, "nodeId": "a", "requestId": "solo-1"})).await;
    let step_id = step["step"]["id"].clone();
    assert_eq!(step["step"]["status"], "running", "{step}");
    host.crash();
    host.restart(|home| std::fs::remove_file(home.join("agent.py")).unwrap()).await;
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let read = host.call("workflowStep", json!({"stepId": step_id})).await;
        if read["step"]["status"] != "running" {
            break;
        }
        assert!(Instant::now() < deadline, "the step stayed running: {read}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let refused = host.refused("workflowStep", json!({"stepId": "missing"})).await;
    assert!(refused.contains("deleted"), "{refused}");
}

#[tokio::test]
async fn a_manual_run_starts_from_the_steps_when_there_is_no_trigger() {
    let host = common::host::Host::start().await;
    let created = host.call("createWorkflow", json!({"title": "Plain", "graph": {"nodes": [], "edges": []}})).await;
    let id = created["workflow"]["id"].as_str().unwrap();
    let graph = json!({
        "nodes": [
            {"id": "p", "kind": "prompt", "at": {"x": 80, "y": 80}, "fields": {"text": "hello"}},
            {"id": "o", "kind": "output", "at": {"x": 400, "y": 80}, "fields": {"target": "notify"}}
        ],
        "edges": [{"id": "p>o:text", "from": "p", "to": "o", "type": "text"}]
    });
    host.call("saveWorkflowGraph", json!({"id": id, "baseRevision": 1, "graph": graph})).await;
    let run = host.call("startWorkflowRun", json!({"id": id, "requestId": "plain-1"})).await;
    let done = wait_done(&host, run["run"]["id"].as_str().unwrap()).await;
    assert_eq!(done["run"]["status"], "done", "{done}");
    let output = done["run"]["steps"].as_array().unwrap().iter().find(|s| s["kind"] == "output").unwrap();
    assert_eq!(output["status"], "done");
    assert_eq!(output["output"], "hello");
}

#[tokio::test]
async fn a_script_notifies_and_a_graph_save_cannot_add_a_step() {
    let host = common::host::Host::start().await;
    let script = "export const meta = { name: \"Ping\", description: \"\", phases: [{ title: \"Send\" }] }\nexport default async function ({ output, args, phase }) {\n  phase(\"Send\")\n  await output({ target: \"notify\", text: args.input })\n  return \"ok\"\n}\n";
    let created = host.call("createWorkflow", json!({"title": "Ping", "script": script})).await;
    let id = created["workflow"]["id"].as_str().unwrap();
    assert_eq!(created["workflow"]["source"], "script");
    assert_eq!(created["workflow"]["editMode"], "script");
    let run = host.call("startWorkflowRun", json!({"id": id, "requestId": "script-1", "input": "hello"})).await;
    let done = wait_done(&host, run["run"]["id"].as_str().unwrap()).await;
    assert_eq!(done["run"]["status"], "done", "{done}");
    assert_eq!(done["run"]["output"], "ok");
    let graph = created["workflow"]["graph"].clone();
    let mut nodes = graph["nodes"].as_array().unwrap().clone();
    nodes
        .push(json!({"id": "a", "kind": "agent", "at": {"x": 480, "y": 80}, "fields": {"botId": "bot", "task": "Hi"}}));
    let refused = host
        .refused(
            "saveWorkflowGraph",
            json!({"id": id, "baseRevision": created["workflow"]["revision"], "graph": {"nodes": nodes, "edges": []}}),
        )
        .await;
    assert!(refused.contains("This workflow is a script"), "{refused}");
}

fn prompted_graph(bot: &str) -> Value {
    json!({
        "nodes": [
            {"id": "t", "kind": "trigger", "at": {"x": 80, "y": 80}, "fields": {"trigger": "manualWithPrompt"}},
            {"id": "a", "kind": "agent", "at": {"x": 480, "y": 80}, "fields": {"botId": bot, "task": ""}}
        ],
        "edges": [{"id": "t>a:text", "from": "t", "to": "a", "type": "text"}]
    })
}

async fn upload_to_workflow(host: &common::host::Host, workflow: &str, name: &str, data: &str) -> String {
    let upload = uuid::Uuid::new_v4().to_string();
    let chunk =
        json!({"workflowId": workflow, "uploadId": upload, "name": name, "offset": 0, "data": data, "done": true});
    let stored = host.call("upload", chunk).await;
    assert_eq!(stored["attachment"]["name"], name, "{stored}");
    upload
}

#[tokio::test]
async fn a_prompted_run_hands_its_text_and_files_to_the_agent() {
    if common::python_missing() {
        return;
    }
    let host = common::host::Host::start().await;
    let bot = host.fixture_bot("Reader", "instructions_agent.py", "standard").await;
    let created = host.call("createWorkflow", json!({"title": "Brief"})).await;
    let id = created["workflow"]["id"].as_str().unwrap();
    let saved =
        host.call("saveWorkflowGraph", json!({"id": id, "baseRevision": 1, "graph": prompted_graph(&bot)})).await;
    assert_eq!(saved["ok"], true, "{saved}");
    assert_eq!(saved["workflow"]["graph"]["nodes"][0]["fields"]["trigger"], "manualWithPrompt");

    let upload = upload_to_workflow(&host, id, "brief.txt", "aGVsbG8=").await;
    let back = host.call("readUpload", json!({"workflowId": id, "uploadId": upload, "offset": 0})).await;
    assert_eq!(back["data"], "aGVsbG8=", "the sheet can show what it sent");

    let prompt = json!({"text": "Summarize the brief", "attachments": [upload]});
    let run = host.call("startWorkflowRun", json!({"id": id, "requestId": "brief-1", "prompt": prompt})).await;
    assert_eq!(run["run"]["prompt"]["text"], "Summarize the brief", "{run}");
    assert_eq!(run["run"]["prompt"]["attachments"][0]["id"], upload.as_str());
    assert_eq!(run["run"]["prompt"]["attachments"][0]["name"], "brief.txt");
    let run_id = run["run"]["id"].as_str().unwrap();
    let done = wait_done(&host, run_id).await;
    let trigger = done["run"]["steps"].as_array().unwrap().iter().find(|s| s["kind"] == "trigger").unwrap();
    assert_eq!(trigger["output"], "Summarize the brief", "the prompt is the trigger's output");

    let asked = host.prompts(&bot).pop().expect("the agent got the step");
    assert!(asked.contains("Summarize the brief"), "{asked}");
    let copied = host.workspace(&bot).join("uploads").join(&upload).join("brief.txt");
    assert_eq!(std::fs::read(&copied).expect("the file is in the bot's own uploads"), b"hello");
    assert!(asked.contains(&upload) && asked.contains("brief.txt"), "the agent reads the file from its path: {asked}");

    let runs = host.call("workflowRuns", json!({"id": id, "limit": 5})).await;
    assert_eq!(runs["runs"][0]["prompt"]["text"], "Summarize the brief", "{runs}");
    assert_eq!(runs["runs"][0]["prompt"]["attachments"][0]["name"], "brief.txt");
}

#[tokio::test]
async fn a_prompted_run_needs_a_prompt_and_files_the_computer_has() {
    let host = common::host::Host::start().await;
    let bot = host.bot("Idle", "default").await;
    let created = host.call("createWorkflow", json!({"title": "Ask"})).await;
    let id = created["workflow"]["id"].as_str().unwrap();
    host.call("saveWorkflowGraph", json!({"id": id, "baseRevision": 1, "graph": prompted_graph(&bot)})).await;

    let bare = host.refused("startWorkflowRun", json!({"id": id, "requestId": "bare"})).await;
    assert!(bare.contains("Write a prompt"), "{bare}");
    let blank = json!({"id": id, "requestId": "blank", "prompt": {"text": "  ", "attachments": []}});
    assert!(host.refused("startWorkflowRun", blank).await.contains("Write a prompt"));

    let missing = uuid::Uuid::new_v4().to_string();
    let unknown = json!({"id": id, "requestId": "unknown", "prompt": {"text": "Go", "attachments": [missing]}});
    let refused = host.refused("startWorkflowRun", unknown).await;
    assert!(refused.contains("isn't on this computer"), "{refused}");
    let escape = json!({"id": id, "requestId": "escape", "prompt": {"text": "Go", "attachments": ["../../token"]}});
    assert!(host.refused("startWorkflowRun", escape).await.contains("isn't on this computer"));
    let number = json!({"id": id, "requestId": "number", "prompt": {"text": "Go", "attachments": [123]}});
    let refused = host.refused("startWorkflowRun", number).await;
    assert!(refused.contains("upload ids"), "a file that isn't an upload id is refused, not dropped: {refused}");
    let loose = json!({"id": id, "requestId": "loose", "prompt": {"text": "Go", "attachments": "a.txt"}});
    assert!(host.refused("startWorkflowRun", loose).await.contains("upload ids"));

    let upload = upload_to_workflow(&host, id, "a.txt", "aGk=").await;
    let many: Vec<&str> = std::iter::repeat_n(upload.as_str(), 21).collect();
    let crowded = json!({"id": id, "requestId": "many", "prompt": {"text": "Go", "attachments": many}});
    let refused = host.refused("startWorkflowRun", crowded).await;
    assert!(refused.contains("at most 20 files"), "{refused}");
    let long = json!({"id": id, "requestId": "long", "prompt": {"text": "x".repeat(32_001), "attachments": []}});
    assert!(host.refused("startWorkflowRun", long).await.contains("too long"));

    let other = host.call("createWorkflow", json!({"title": "Other"})).await;
    let other_id = other["workflow"]["id"].as_str().unwrap();
    host.call("saveWorkflowGraph", json!({"id": other_id, "baseRevision": 1, "graph": prompted_graph(&bot)})).await;
    let borrowed = json!({"id": other_id, "requestId": "borrowed", "prompt": {"text": "Go", "attachments": [upload]}});
    let refused = host.refused("startWorkflowRun", borrowed).await;
    assert!(refused.contains("isn't on this computer"), "another workflow's file is not this one's: {refused}");

    let runs = host.call("workflowRuns", json!({"id": id, "limit": 5})).await;
    assert_eq!(runs["runs"].as_array().unwrap().len(), 0, "no refused run was recorded: {runs}");
}

#[tokio::test]
async fn a_prompted_run_takes_twenty_files_and_the_longest_text() {
    let host = common::host::Host::start().await;
    let created = host.call("createWorkflow", json!({"title": "Edges"})).await;
    let id = created["workflow"]["id"].as_str().unwrap();
    // An approval waits for a person, so no agent starts.
    let graph = json!({
        "nodes": [
            {"id": "t", "kind": "trigger", "at": {"x": 80, "y": 80}, "fields": {"trigger": "manualWithPrompt"}},
            {"id": "a", "kind": "approval", "at": {"x": 480, "y": 80}, "fields": {"question": "Read?"}}
        ],
        "edges": [{"id": "t>a:text", "from": "t", "to": "a", "type": "text"}]
    });
    let saved = host.call("saveWorkflowGraph", json!({"id": id, "baseRevision": 1, "graph": graph})).await;
    assert_eq!(saved["ok"], true, "{saved}");

    let mut files = Vec::new();
    for n in 0..20 {
        files.push(upload_to_workflow(&host, id, &format!("f{n}.txt"), "aGk=").await);
    }
    let full = json!({"id": id, "requestId": "twenty", "prompt": {"text": "Go", "attachments": files}});
    let run = host.call("startWorkflowRun", full).await;
    assert_eq!(run["run"]["prompt"]["attachments"].as_array().map(Vec::len), Some(20), "{run}");
    host.call("stopWorkflowRun", json!({"runId": run["run"]["id"]})).await;
    wait_status(&host, run["run"]["id"].as_str().unwrap(), "stopped").await;

    let text = "x".repeat(32_000);
    let long = json!({"id": id, "requestId": "longest", "prompt": {"text": text, "attachments": []}});
    let run = host.call("startWorkflowRun", long).await;
    assert_eq!(run["run"]["prompt"]["text"].as_str().map(str::len), Some(32_000), "{run}");
}

async fn wait_done(host: &common::host::Host, run_id: &str) -> Value {
    wait_status(host, run_id, "done").await
}

async fn wait_status(host: &common::host::Host, run_id: &str, status: &str) -> Value {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let detail = host.call("workflowRun", json!({"runId": run_id})).await;
        if detail["run"]["status"] == status {
            return detail;
        }
        assert!(Instant::now() < deadline, "run stayed {}: {detail}", detail["run"]["status"]);
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}
