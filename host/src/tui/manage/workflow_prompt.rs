//! A manual run whose trigger asks for a prompt: the workflow is read first, then a box asks for the prompt.

use serde_json::{Map, Value, json};

use super::super::app::{App, Editor, Overlay};
use super::{Fields, Input, Reply, Submit, WorkflowReply};
use crate::workflows::{Graph, wants_prompt};

impl App {
    /// The workflow `id` was read for a run: it starts now, or the prompt box opens over its sheet.
    pub(in crate::tui) fn start_or_ask(&mut self, id: &str, v: &Value) {
        let graph = serde_json::from_value::<Graph>(v["workflow"]["graph"].clone()).ok();
        if graph.is_some_and(|g| wants_prompt(&g, None)) {
            self.overlays.push(Overlay::Fields(Box::new(prompt_fields(id))));
        } else {
            self.start_workflow_run(id, None, Reply::Workflow(WorkflowReply::Started));
        }
    }

    pub(in crate::tui) fn submit_workflow_prompt(&mut self, id: &str, values: &Map<String, Value>) {
        let prompt = json!({"text": values.get("prompt").cloned().unwrap_or_default(), "attachments": []});
        self.start_workflow_run(id, Some(&prompt), Reply::WorkflowPrompted);
    }

    /// The prompted run started: the box closes and the sheet shows the run.
    pub(in crate::tui) fn workflow_prompted(&mut self, v: &Value) {
        if let Some(i) = self.overlays.iter().rposition(|o| matches!(o, Overlay::Fields(_))) {
            self.overlays.truncate(i);
        }
        self.workflow_started(v);
    }

    fn start_workflow_run(&mut self, id: &str, prompt: Option<&Value>, reply: Reply) {
        let body = json!({"id": id, "requestId": uuid::Uuid::new_v4().to_string(), "prompt": prompt});
        self.sheet("startWorkflowRun", body, reply);
    }
}

fn prompt_fields(id: &str) -> Fields {
    Fields {
        title: "Run with a prompt".into(),
        note: "The workflow starts from what you write. ⇧↵ new line, ↵ runs.".into(),
        choices: vec![],
        choice: 0,
        inputs: vec![Input {
            name: "prompt".into(),
            label: "Prompt".into(),
            secret: false,
            required: true,
            multiline: true,
            placeholder: "What should this run work on?".into(),
            ed: Editor::with(""),
        }],
        cursor: 0,
        error: None,
        saving: false,
        submit: Submit::WorkflowPrompt(id.to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::app::{App, Overlay, next_request, recording_host};
    use super::super::workflows::WorkflowPage;
    use super::super::{Reply, WorkflowReply};
    use crate::tui::net::Client;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use serde_json::json;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    #[tokio::test]
    async fn a_run_asks_for_its_prompt_only_when_its_trigger_wants_one() {
        let (base, mut requests) = recording_host().await;
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let mut app = App::new(Client::new(&base, Some("token")), tx, String::new());
        app.host_version = "2.0.0".into();
        app.workflows = true;
        app.open_workflows();
        assert!(next_request(&mut requests).await.starts_with("POST /api/workflows "));
        app.workflow_reply(WorkflowReply::List, &json!({"workflows": [{"id": "w", "title": "W"}]}));
        let Some(Overlay::Workflows(sheet)) = app.overlays.pop() else { panic!("the workflows sheet") };
        let back = app.workflows_key(*sheet, key(KeyCode::Char('r')));
        assert!(matches!(back, Some(Overlay::Workflows(_))));
        let request = next_request(&mut requests).await;
        assert!(request.starts_with("POST /api/workflow "), "{request}");
        app.overlays.push(back.expect("the sheet"));

        // A plain manual trigger starts at once, as before.
        app.workflow_reply(
            WorkflowReply::Start("w".into()),
            &json!({"workflow": {"id": "w", "graph": graph("manual")}}),
        );
        let request = next_request(&mut requests).await;
        assert!(
            request.starts_with("POST /api/startWorkflowRun ") && request.contains(r#""prompt":null"#),
            "{request}"
        );
        assert!(!matches!(app.overlays.last(), Some(Overlay::Fields(_))), "no prompt box");

        // One that asks for a prompt opens the box, which refuses an empty prompt and runs with the one written.
        app.workflow_reply(
            WorkflowReply::Start("w".into()),
            &json!({"workflow": {"id": "w", "graph": graph("manualWithPrompt")}}),
        );
        let Some(Overlay::Fields(f)) = app.overlays.pop() else { panic!("the prompt box") };
        let Some(Overlay::Fields(f)) = app.fields_key(f, key(KeyCode::Enter)) else { panic!("still open") };
        assert_eq!(f.error.as_deref(), Some("Prompt is required."));
        let mut f = Some(Overlay::Fields(f));
        for c in "ship it".chars() {
            let Some(Overlay::Fields(open)) = f else { panic!("still open") };
            f = app.fields_key(open, key(KeyCode::Char(c)));
        }
        let Some(Overlay::Fields(open)) = f else { panic!("still open") };
        let f = app.fields_key(open, key(KeyCode::Enter));
        let request = next_request(&mut requests).await;
        assert!(
            request.starts_with("POST /api/startWorkflowRun ")
                && request.contains(r#""prompt":{"text":"ship it","attachments":[]}"#),
            "{request}"
        );
        app.overlays.push(f.expect("the box waits for the run"));
        app.on_sheet_reply(Reply::WorkflowPrompted, Ok(json!({"run": {"id": "r", "workflowId": "w"}})));
        let Some(Overlay::Workflows(sheet)) = app.overlays.last() else { panic!("the box closed over the sheet") };
        assert!(matches!(sheet.page, WorkflowPage::Run(_)), "the run opens");
    }

    fn graph(trigger: &str) -> serde_json::Value {
        json!({
            "nodes": [
                {"id": "t", "kind": "trigger", "at": {"x": 0, "y": 0}, "fields": {"trigger": trigger}},
                {"id": "a", "kind": "approval", "at": {"x": 0, "y": 0}, "fields": {}}
            ],
            "edges": [{"id": "t>a", "from": "t", "to": "a", "type": "text"}]
        })
    }
}
