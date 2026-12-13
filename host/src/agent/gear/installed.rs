//! Everything Claude Code and Codex can use on this computer, for Extensions › Installed: skills in their own folders
//! and in their plugins, and MCP servers in their config files, project scopes included, turned off or not. Read only:
//! nothing is started and no provider is asked, so a server's status stays unknown. The files are untrusted: names are
//! cut to a line, a server's detail is a command without credentials or a URL's origin, env values never leave.

use serde_json::{Value, json};
use std::path::Path;

use super::{NAME_CHARS, clip, connectors, plugins, skills};

/// The agents whose files Installed reads.
const AGENTS: &[&str] = &["claude", "codex"];

/// `{ items: [{kind, name, detail, agent, source, plugin?, scope, project?, enabled, status}] }`.
pub async fn list() -> Value {
    match tokio::task::spawn_blocking(|| scan(&dirs::home_dir().unwrap_or_default())).await {
        Ok(items) => json!({ "items": items }),
        Err(e) => {
            tracing::warn!(error = format!("{e:#}"), "listing what the agents can use");
            json!({ "items": [] })
        }
    }
}

fn scan(home: &Path) -> Vec<Value> {
    if home.as_os_str().is_empty() {
        return Vec::new();
    }
    let mut items = Vec::new();
    for agent in AGENTS {
        own_skills(agent, home, &mut items);
        plugin_skills(agent, home, &mut items);
        servers(agent, home, &mut items);
    }
    items
}

fn own_skills(agent: &str, home: &Path, items: &mut Vec<Value>) {
    for root in super::homes(home, skills::roots(agent)) {
        for skill in skills::in_folder(&root) {
            items.push(item("skill", &skill.name, &skill.description, agent, None, None, true));
        }
    }
}

fn plugin_skills(agent: &str, home: &Path, items: &mut Vec<Value>) {
    for (plugin, enabled) in plugins::installed(agent, home) {
        let plugin = clip(&plugin, NAME_CHARS);
        for folder in codync_agent::skill_files::plugin_skill_folders(agent, home, &plugin) {
            for skill in skills::in_folder(&folder) {
                let name = format!("{plugin}:{}", skill.name);
                items.push(item("skill", &name, &skill.description, agent, Some(&plugin), None, enabled));
            }
        }
    }
}

fn servers(agent: &str, home: &Path, items: &mut Vec<Value>) {
    for file in super::homes(home, connectors::files(agent)) {
        for s in connectors::servers(&file) {
            items.push(item("connector", &s.name, &s.detail, agent, None, s.project.as_deref(), s.enabled));
        }
    }
}

fn item(
    kind: &str,
    name: &str,
    detail: &str,
    agent: &str,
    plugin: Option<&str>,
    project: Option<&str>,
    enabled: bool,
) -> Value {
    json!({
        "kind": kind,
        "name": name,
        "detail": detail,
        "agent": agent,
        "source": if plugin.is_some() { "plugin" } else { "agent" },
        "plugin": plugin,
        "scope": if project.is_some() { "project" } else { "user" },
        "project": project,
        "enabled": enabled,
        "status": "unknown",
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().expect("parent")).expect("dir");
        std::fs::write(path, text).expect("write");
    }

    fn find<'a>(items: &'a [Value], name: &str) -> &'a Value {
        items.iter().find(|i| i["name"] == name).unwrap_or_else(|| panic!("{name} missing from {items:?}"))
    }

    #[test]
    fn installed_lists_every_skill_and_server_the_agents_see_without_their_secrets() {
        let root = std::env::temp_dir().join(format!("codync-installed-{}", uuid::Uuid::new_v4()));
        let home = root.join("home");
        write(&home.join(".claude/skills/review/SKILL.md"), "---\nname: review\ndescription: Review a diff\n---\n");
        let plugin = root.join("cache/tools/1.0.0");
        write(&plugin.join("skills/lint/SKILL.md"), "---\nname: lint\ndescription: Lint\n---\n");
        let index = json!({"plugins": {"tools@market": [{"scope": "user", "installPath": plugin}]}});
        write(&home.join(".claude/plugins/installed_plugins.json"), &index.to_string());
        write(&home.join(".claude/settings.json"), r#"{"enabledPlugins": {"tools@market": false}}"#);
        let claude = json!({
            "mcpServers": {"github": {"command": "npx", "args": ["gh-mcp", "--token", "ghp_secret123"], "env": {"GITHUB_TOKEN": "ghp_env456"}}},
            "projects": {"/work/app": {"mcpServers": {"db": {"url": "https://db.example.com/mcp/s/key789"}}, "disabledMcpServers": ["db"]}}
        });
        write(&home.join(".claude.json"), &claude.to_string());
        let codex = "[mcp_servers.search]\ncommand = \"search-mcp\"\nenabled = false\n\n[mcp_servers.jira]\n\
                     command = \"jira-mcp\"\nargs = [\"--api-key\", \"jira_secret321\"]\n\n[mcp_servers.jira.env]\n\
                     JIRA_TOKEN = \"jira_env654\"\n";
        write(&home.join(".codex/config.toml"), codex);
        write(&home.join(".codex/skills/ship/SKILL.md"), "---\nname: ship\ndescription: Ship it\n---\n");

        let items = scan(&home);
        let text = serde_json::to_string(&items).expect("json");
        let _ = std::fs::remove_dir_all(&root);

        let review = find(&items, "review");
        assert_eq!(
            (&review["agent"], &review["source"], &review["kind"]),
            (&json!("claude"), &json!("agent"), &json!("skill"))
        );
        let lint = find(&items, "tools:lint");
        assert_eq!(
            (&lint["source"], &lint["plugin"], &lint["enabled"]),
            (&json!("plugin"), &json!("tools"), &json!(false))
        );
        let github = find(&items, "github");
        assert_eq!(
            (&github["scope"], &github["enabled"], &github["status"]),
            (&json!("user"), &json!(true), &json!("unknown"))
        );
        let db = find(&items, "db");
        assert_eq!(
            (&db["scope"], &db["project"], &db["enabled"]),
            (&json!("project"), &json!("/work/app"), &json!(false))
        );
        assert_eq!(db["detail"], "https://db.example.com");
        let search = find(&items, "search");
        assert_eq!((&search["agent"], &search["enabled"]), (&json!("codex"), &json!(false)));
        assert_eq!(find(&items, "ship")["agent"], "codex");
        assert_eq!((&find(&items, "jira")["agent"], &find(&items, "jira")["enabled"]), (&json!("codex"), &json!(true)));
        for secret in
            ["ghp_secret123", "ghp_env456", "key789", "GITHUB_TOKEN", "jira_secret321", "jira_env654", "JIRA_TOKEN"]
        {
            assert!(!text.contains(secret), "{secret} leaked: {text}");
        }
    }

    #[test]
    fn nothing_is_read_without_a_home() {
        assert_eq!(scan(Path::new("")), [] as [Value; 0]);
    }
}
