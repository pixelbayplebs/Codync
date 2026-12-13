//! A harness's own multiple-choice questions (Claude Code's `AskUserQuestion` tool, Codex's `requestUserInput`) as
//! ACP `elicitation/create` forms, asked one at a time: each a form with one string field, `answer`. A question with
//! options lists them as titled consts (`oneOf`), and one that also takes the user's own words adds any string beside
//! them (`anyOf`); one without options takes free text.

use super::serve::Client;
use serde_json::{Map, Value, json};

/// One question: its text, a short header, its options (label, what it means), and whether the user's own words
/// answer it too.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Question {
    /// What the harness names its answer by (Claude Code: the question's text; Codex: its id).
    key: String,
    text: String,
    header: Option<String>,
    options: Vec<(String, Option<String>)>,
    own_words: bool,
}

/// Claude Code's `AskUserQuestion` input as questions; its UI always offers "Other", so own words answer each too.
pub(crate) fn claude_questions(input: &Value) -> Vec<Question> {
    let list = input["questions"].as_array().into_iter().flatten();
    list.filter_map(|q| {
        let text = q["question"].as_str()?.to_owned();
        Some(Question {
            key: text.clone(),
            text,
            header: string(&q["header"]),
            options: options(&q["options"]),
            own_words: true,
        })
    })
    .collect()
}

/// Claude Code's answer to `AskUserQuestion`: its input with each answer under its question's text.
pub(crate) fn claude_answer(input: &Value, answers: &[String]) -> Value {
    let questions = claude_questions(input);
    let by_question: Map<String, Value> =
        questions.iter().zip(answers).map(|(q, a)| (q.key.clone(), a.clone().into())).collect();
    let mut updated = input.clone();
    updated["answers"] = by_question.into();
    json!({"behavior": "allow", "updatedInput": updated})
}

/// Codex's `item/tool/requestUserInput` questions; `None` when one asks for a secret, which a chat would keep.
pub(crate) fn codex_questions(params: &Value) -> Option<Vec<Question>> {
    let list = params["questions"].as_array().into_iter().flatten();
    list.map(|q| {
        if q["isSecret"] == true {
            return None;
        }
        let options = options(&q["options"]);
        Some(Question {
            key: q["id"].as_str()?.to_owned(),
            text: q["question"].as_str()?.to_owned(),
            header: string(&q["header"]),
            own_words: options.is_empty() || q["isOther"] == true,
            options,
        })
    })
    .collect()
}

/// Codex's answer: each answer under its question's id.
pub(crate) fn codex_answer(questions: &[Question], answers: &[String]) -> Value {
    let by_id: Map<String, Value> =
        questions.iter().zip(answers).map(|(q, a)| (q.key.clone(), json!({"answers": [a]}))).collect();
    json!({"answers": by_id})
}

/// The `elicitation/create` params asking `question` in session `session`.
pub(crate) fn form(session: &str, question: &Question) -> Value {
    let mut field = json!({"type": "string"});
    if let Some(header) = &question.header {
        field["title"] = header.clone().into();
    }
    let mut choices: Vec<Value> = question
        .options
        .iter()
        .map(|(label, about)| {
            let mut option = json!({"const": label, "title": label});
            if let Some(about) = about {
                option["description"] = about.clone().into();
            }
            option
        })
        .collect();
    if !choices.is_empty() {
        let key = if question.own_words {
            choices.push(json!({"type": "string"}));
            "anyOf"
        } else {
            "oneOf"
        };
        field[key] = choices.into();
    }
    json!({"sessionId": session, "mode": "form", "message": question.text,
        "requestedSchema": {"type": "object", "properties": {"answer": field}, "required": ["answer"]}})
}

/// The user's answer in an `elicitation/create` reply: an accepted, non-empty `answer`.
pub(crate) fn answer(reply: &Value) -> Option<String> {
    if reply["action"] != "accept" {
        return None;
    }
    reply["content"]["answer"].as_str().map(str::trim).filter(|a| !a.is_empty()).map(str::to_owned)
}

/// Asks the client each question in turn; `None` as soon as one goes unanswered (declined, cancelled, or the client
/// couldn't ask), so no half-answered set goes back.
pub(crate) async fn ask_all(client: &Client, session: &str, questions: &[Question]) -> Option<Vec<String>> {
    let mut answers = Vec::with_capacity(questions.len());
    for question in questions {
        match client.request("elicitation/create", form(session, question)).await {
            Ok(reply) => answers.push(answer(&reply)?),
            Err(e) => {
                tracing::debug!(target: "agent", error = format!("{e:#}"), "asking the client a question");
                return None;
            }
        }
    }
    (!answers.is_empty()).then_some(answers)
}

fn string(value: &Value) -> Option<String> {
    value.as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned)
}

fn options(value: &Value) -> Vec<(String, Option<String>)> {
    let list = value.as_array().into_iter().flatten();
    list.filter_map(|o| Some((string(&o["label"])?, string(&o["description"])))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn claude_input() -> Value {
        json!({"questions": [
            {"question": "Which database?", "header": "Database", "multiSelect": false, "options": [
                {"label": "SQLite", "description": "One file, no server"},
                {"label": "Postgres", "description": "The one we already run"}]},
            {"question": "Which checks?", "header": "Checks", "multiSelect": true, "options": [
                {"label": "Lint"}, {"label": "Tests"}]}]})
    }

    #[test]
    fn a_question_with_options_asks_for_one_of_them_or_the_users_own_words() {
        let questions = claude_questions(&claude_input());
        assert_eq!(questions.len(), 2);
        let form = form("s1", &questions[0]);
        assert_eq!(form["sessionId"], "s1");
        assert_eq!(form["mode"], "form");
        assert_eq!(form["message"], "Which database?");
        let field = &form["requestedSchema"]["properties"]["answer"];
        assert_eq!(field["type"], "string");
        assert_eq!(field["title"], "Database");
        assert_eq!(
            field["anyOf"],
            json!([
                {"const": "SQLite", "title": "SQLite", "description": "One file, no server"},
                {"const": "Postgres", "title": "Postgres", "description": "The one we already run"},
                {"type": "string"}
            ])
        );
        assert_eq!(form["requestedSchema"]["required"], json!(["answer"]));
    }

    #[test]
    fn claude_code_hears_each_answer_under_its_question() {
        let input = claude_input();
        let answer = claude_answer(&input, &["Postgres".to_owned(), "Lint, Tests".to_owned()]);
        assert_eq!(answer["behavior"], "allow");
        assert_eq!(answer["updatedInput"]["questions"], input["questions"]);
        assert_eq!(
            answer["updatedInput"]["answers"],
            json!({"Which database?": "Postgres", "Which checks?": "Lint, Tests"})
        );
    }

    #[test]
    fn codex_hears_each_answer_under_its_id_and_never_asks_for_a_secret_in_a_chat() {
        let params = json!({"threadId": "t", "turnId": "u", "itemId": "i", "questions": [
            {"id": "db", "header": "Database", "question": "Which database?", "isOther": false, "isSecret": false,
             "options": [{"label": "SQLite", "description": "One file"}, {"label": "Postgres", "description": ""}]},
            {"id": "name", "header": "Name", "question": "What do we call it?", "isOther": false, "isSecret": false,
             "options": null}]});
        let questions = codex_questions(&params).expect("no secret is asked");
        let field = &form("s1", &questions[0])["requestedSchema"]["properties"]["answer"];
        assert_eq!(
            field["oneOf"],
            json!([
                {"const": "SQLite", "title": "SQLite", "description": "One file"},
                {"const": "Postgres", "title": "Postgres"}
            ]),
            "isOther false: only an option answers it"
        );
        let free = &form("s1", &questions[1])["requestedSchema"]["properties"]["answer"];
        assert_eq!(free, &json!({"type": "string", "title": "Name"}), "no options: the user's words answer it");
        assert_eq!(
            codex_answer(&questions, &["SQLite".to_owned(), "codync".to_owned()]),
            json!({"answers": {"db": {"answers": ["SQLite"]}, "name": {"answers": ["codync"]}}})
        );
        let secret = json!({"questions": [{"id": "key", "question": "Your API key?", "isSecret": true}]});
        assert!(codex_questions(&secret).is_none());
    }

    #[test]
    fn only_an_accepted_reply_is_an_answer() {
        assert_eq!(
            answer(&json!({"action": "accept", "content": {"answer": "Postgres"}})).as_deref(),
            Some("Postgres")
        );
        assert_eq!(answer(&json!({"action": "decline"})), None);
        assert_eq!(answer(&json!({"action": "cancel"})), None);
        assert_eq!(answer(&json!({"action": "accept", "content": {"answer": "  "}})), None);
    }
}
