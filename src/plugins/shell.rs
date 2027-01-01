use crate::config::AppConfig;
use crate::core::model::{
    BuiltInIcon, IconKey, ResultAction, SearchResult, SecondaryAction,
};
use crate::plugins::{Plugin, QueryContext};

/// Shell 命令执行插件（`>` 前缀，支持 PowerShell/CMD 与管理员运行）
pub struct ShellPlugin;

impl ShellPlugin {
    pub fn new() -> Self {
        Self
    }
}

impl Default for ShellPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for ShellPlugin {
    fn id(&self) -> &'static str {
        "shell"
    }

    fn name(&self) -> &'static str {
        "Shell 命令"
    }

    fn is_enabled(&self, config: &AppConfig) -> bool {
        config.plugins.shell_enabled
    }

    fn query(&self, ctx: &QueryContext<'_>) -> Vec<SearchResult> {
        let prefix = ctx.config.plugins.shell_prefix.as_str();
        if prefix.is_empty() {
            return Vec::new();
        }
        let trimmed = ctx.trimmed.trim();
        let Some(rest) = trimmed.strip_prefix(prefix) else {
            return Vec::new();
        };
        let command = rest.trim();

        // 仅输入前缀：返回引导提示项
        if command.is_empty() {
            return vec![SearchResult {
                id: "shell:hint".to_string(),
                plugin_id: "shell",
                title: "输入要执行的 Shell 命令".to_string(),
                subtitle: format!(
                    "例如：{} ipconfig /all 或 {} Get-Process",
                    prefix, prefix
                ),
                icon: IconKey::BuiltIn(BuiltInIcon::Shell),
                score: 820,
                matched_indices: Vec::new(),
                require_confirm: false,
                primary_action: ResultAction::Noop,
                secondary_actions: Vec::new(),
            }];
        }

        // 输入了实际命令：提供普通执行与管理员执行两个入口
        let secondary = SecondaryAction {
            label: "以管理员身份运行".to_string(),
            shortcut_hint: "Ctrl+Shift+Enter",
            action: ResultAction::RunShell {
                command: command.to_string(),
                as_admin: true,
            },
        };

        vec![SearchResult {
            id: format!("shell:{}", command),
            plugin_id: "shell",
            title: format!("运行：{}", command),
            subtitle: "在 PowerShell 中执行命令（Ctrl+Shift+Enter 以管理员身份运行）".to_string(),
            icon: IconKey::BuiltIn(BuiltInIcon::Shell),
            score: 960,
            matched_indices: Vec::new(),
            require_confirm: false,
            primary_action: ResultAction::RunShell {
                command: command.to_string(),
                as_admin: false,
            },
            secondary_actions: vec![secondary],
        }]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::frecency::FrecencyStore;
    use crate::indexer::AppCatalog;

    fn query_with_config(input: &str, cfg: &AppConfig) -> Vec<SearchResult> {
        let catalog = AppCatalog::default();
        let frecency = FrecencyStore::default();
        let ctx = QueryContext {
            raw: input,
            trimmed: input.trim(),
            config: cfg,
            catalog: &catalog,
            frecency: &frecency,
        };
        ShellPlugin::new().query(&ctx)
    }

    fn query_shell(input: &str) -> Vec<SearchResult> {
        query_with_config(input, &AppConfig::default())
    }

    #[test]
    fn command_after_prefix_produces_primary_and_admin_actions() {
        let results = query_shell("> echo hello");
        assert_eq!(results.len(), 1);
        let r = &results[0];
        assert_eq!(r.score, 960);
        assert_eq!(r.plugin_id, "shell");
        assert_eq!(r.icon, IconKey::BuiltIn(BuiltInIcon::Shell));
        assert_eq!(
            r.primary_action,
            ResultAction::RunShell {
                command: "echo hello".to_string(),
                as_admin: false,
            }
        );
        assert_eq!(r.secondary_actions.len(), 1);
        let sec = &r.secondary_actions[0];
        assert!(sec.label.contains("管理员"));
        assert_eq!(sec.shortcut_hint, "Ctrl+Shift+Enter");
        assert_eq!(
            sec.action,
            ResultAction::RunShell {
                command: "echo hello".to_string(),
                as_admin: true,
            }
        );
        // 通过模型辅助方法也应得到管理员动作
        assert_eq!(
            r.admin_action(),
            Some(ResultAction::RunShell {
                command: "echo hello".to_string(),
                as_admin: true,
            })
        );
    }

    #[test]
    fn command_preserves_inner_whitespace_and_args() {
        let results = query_shell(">   ipconfig  /all   ");
        assert_eq!(results.len(), 1);
        assert_eq!(
            results[0].primary_action,
            ResultAction::RunShell {
                command: "ipconfig  /all".to_string(),
                as_admin: false,
            }
        );
    }

    #[test]
    fn bare_prefix_returns_hint_noop() {
        for input in [">", "> ", ">   "] {
            let results = query_shell(input);
            assert_eq!(results.len(), 1, "输入 {:?} 应返回提示项", input);
            let r = &results[0];
            assert_eq!(r.primary_action, ResultAction::Noop);
            assert_eq!(r.icon, IconKey::BuiltIn(BuiltInIcon::Shell));
            assert!(r.secondary_actions.is_empty());
            assert!(r.title.contains("命令"));
        }
    }

    #[test]
    fn only_triggers_with_prefix() {
        assert!(query_shell("echo hello").is_empty());
        assert!(query_shell("notepad").is_empty());
        assert!(query_shell("").is_empty());
        assert!(query_shell(">>").len() == 1);
        assert_eq!(
            query_shell(">>")[0].primary_action,
            ResultAction::RunShell {
                command: ">".to_string(),
                as_admin: false,
            }
        );
    }

    #[test]
    fn custom_prefix_from_config() {
        let mut cfg = AppConfig::default();
        cfg.plugins.shell_prefix = "$".to_string();
        assert!(query_with_config("> whoami", &cfg).is_empty());
        let results = query_with_config("$ whoami", &cfg);
        assert_eq!(results.len(), 1);
        assert_eq!(
            results[0].primary_action,
            ResultAction::RunShell {
                command: "whoami".to_string(),
                as_admin: false,
            }
        );
    }
}
