use crate::config::{AppConfig, WebShortcut};
use crate::core::model::{BuiltInIcon, IconKey, ResultAction, SearchResult};
use crate::core::pinyin::PinyinIndex;
use crate::plugins::{Plugin, QueryContext};

/// 网页搜索引擎、自定义快捷网址与直达 URL 插件
pub struct WebSearchPlugin;

impl WebSearchPlugin {
    pub fn new() -> Self {
        Self
    }

    /// 标准 UTF-8 URL 百分号编码（保留 RFC 3986 unreserved 字符，空格编码为 `%20`）
    fn percent_encode(input: &str) -> String {
        const HEX: &[u8; 16] = b"0123456789ABCDEF";
        let mut out = String::with_capacity(input.len() * 3);
        for &b in input.as_bytes() {
            if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
                out.push(b as char);
            } else {
                out.push('%');
                out.push(HEX[(b >> 4) as usize] as char);
                out.push(HEX[(b & 0x0f) as usize] as char);
            }
        }
        out
    }

    /// 识别 `http://` / `https://` 或省协议域名（如 `example.com`、`docs.rs`）
    fn detect_direct_url(input: &str) -> Option<String> {
        let s = input.trim();
        if s.is_empty() || s.chars().any(|c| c.is_whitespace()) {
            return None;
        }
        let lower = s.to_ascii_lowercase();
        if lower.starts_with("https://") || lower.starts_with("http://") {
            let rest = if lower.starts_with("https://") {
                &s[8..]
            } else {
                &s[7..]
            };
            if rest.is_empty() {
                return None;
            }
            return Some(s.to_string());
        }
        if looks_like_domain(s) {
            return Some(format!("https://{}", s));
        }
        None
    }

    /// 构建引擎搜索命中结果
    fn engine_result(shortcut: &WebShortcut, query: &str, url: String) -> SearchResult {
        SearchResult {
            id: format!("web:search:{}:{}", shortcut.keyword, query),
            plugin_id: "web_search",
            title: format!("{}：{}", shortcut.name, query),
            subtitle: url.clone(),
            icon: IconKey::BuiltIn(BuiltInIcon::Web),
            score: 950,
            matched_indices: Vec::new(),
            require_confirm: false,
            primary_action: ResultAction::OpenUrl { url },
            secondary_actions: Vec::new(),
        }
    }

    /// 构建仅输入引擎关键词时的提示项（自动补全为 `<keyword> `）
    fn keyword_hint(shortcut: &WebShortcut) -> SearchResult {
        let keyword = shortcut.keyword.trim();
        SearchResult {
            id: format!("web:hint:{}", keyword),
            plugin_id: "web_search",
            title: shortcut.name.clone(),
            subtitle: format!("输入搜索内容后回车，例如：{} rust", keyword),
            icon: IconKey::BuiltIn(BuiltInIcon::Web),
            score: 760,
            matched_indices: Vec::new(),
            require_confirm: false,
            primary_action: ResultAction::SetQueryText {
                text: format!("{} ", keyword),
            },
            secondary_actions: Vec::new(),
        }
    }

    /// 构建直达快捷网址结果
    fn shortcut_result(
        shortcut: &WebShortcut,
        score: i32,
        matched_indices: Vec<usize>,
    ) -> SearchResult {
        let url = shortcut.url_template.clone();
        SearchResult {
            id: format!("web:shortcut:{}", shortcut.keyword),
            plugin_id: "web_search",
            title: shortcut.name.clone(),
            subtitle: url.clone(),
            icon: IconKey::BuiltIn(BuiltInIcon::Web),
            score,
            matched_indices,
            require_confirm: false,
            primary_action: ResultAction::OpenUrl { url },
            secondary_actions: Vec::new(),
        }
    }

    fn query_impl(&self, input: &str, config: &AppConfig) -> Vec<SearchResult> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return Vec::new();
        }

        // 规则 1：直达 URL 优先识别
        if let Some(url) = Self::detect_direct_url(trimmed) {
            return vec![SearchResult {
                id: format!("web:url:{}", url),
                plugin_id: "web_search",
                title: url.clone(),
                subtitle: "在默认浏览器中打开网址".to_string(),
                icon: IconKey::BuiltIn(BuiltInIcon::Web),
                score: 990,
                matched_indices: Vec::new(),
                require_confirm: false,
                primary_action: ResultAction::OpenUrl { url },
                secondary_actions: Vec::new(),
            }];
        }

        // 规则 2：遍历配置的搜索引擎与快捷网址
        let mut results = Vec::new();
        for shortcut in &config.web_shortcuts {
            let keyword = shortcut.keyword.trim();
            if keyword.is_empty() {
                continue;
            }

            if shortcut.url_template.contains("{q}") {
                let Some(end) = starts_with_keyword_ci(trimmed, keyword) else {
                    continue;
                };
                let rest = &trimmed[end..];
                if rest.is_empty() {
                    // 仅输入关键词：提示并补全为 `<keyword> `
                    results.push(Self::keyword_hint(shortcut));
                    continue;
                }
                let Some(first) = rest.chars().next() else {
                    continue;
                };
                if !first.is_whitespace() {
                    continue;
                }
                let query = rest.trim();
                if query.is_empty() {
                    results.push(Self::keyword_hint(shortcut));
                    continue;
                }
                let encoded = Self::percent_encode(query);
                let url = shortcut.url_template.replace("{q}", &encoded);
                results.push(Self::engine_result(shortcut, query, url));
            } else {
                // 快捷网址（无 {q}）：支持精确关键词与中文名称拼音匹配
                let exact_keyword = starts_with_keyword_ci(trimmed, keyword)
                    .map(|end| end == trimmed.len())
                    .unwrap_or(false);
                if exact_keyword {
                    results.push(Self::shortcut_result(shortcut, 930, Vec::new()));
                    continue;
                }

                let name_index = PinyinIndex::new(&shortcut.name);
                if let Some(m) = name_index.match_query(trimmed) {
                    results.push(Self::shortcut_result(shortcut, 890, m.matched_indices));
                    continue;
                }
                let keyword_index = PinyinIndex::new(keyword);
                if keyword_index.match_query(trimmed).is_some() {
                    results.push(Self::shortcut_result(shortcut, 880, Vec::new()));
                }
            }
        }

        results.sort_by(|a, b| b.score.cmp(&a.score));
        results
    }
}

/// 大小写不敏感的前缀匹配，返回匹配结束的字节位置
fn starts_with_keyword_ci(input: &str, keyword: &str) -> Option<usize> {
    if keyword.is_empty() {
        return None;
    }
    let mut iter = input.char_indices();
    let mut end = 0usize;
    for kw_ch in keyword.chars() {
        let (idx, ch) = iter.next()?;
        if ch != kw_ch && ch.to_ascii_lowercase() != kw_ch.to_ascii_lowercase() {
            return None;
        }
        end = idx + ch.len_utf8();
    }
    Some(end)
}

/// 判断无协议字符串是否形如合法域名（可选端口、路径、查询串与锚点）
fn looks_like_domain(s: &str) -> bool {
    // 截取主机与端口部分（路径/查询/锚点不参与域名合法性检查）
    let host_port_end = s
        .find(|c| c == '/' || c == '?' || c == '#')
        .unwrap_or(s.len());
    let host_port = &s[..host_port_end];
    if host_port.is_empty() {
        return false;
    }

    // 可选端口（必须为纯数字）
    let host = if let Some((h, port)) = host_port.rsplit_once(':') {
        if h.is_empty() || port.is_empty() || !port.chars().all(|c| c.is_ascii_digit()) {
            return false;
        }
        h
    } else {
        host_port
    };

    if host.is_empty() || host.starts_with('.') || host.ends_with('.') {
        return false;
    }
    let labels: Vec<&str> = host.split('.').collect();
    if labels.len() < 2 {
        return false;
    }
    for label in &labels {
        if label.is_empty() || label.len() > 63 {
            return false;
        }
        if label.starts_with('-') || label.ends_with('-') {
            return false;
        }
        if !label
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-')
        {
            return false;
        }
    }
    // 顶级域必须是至少 2 位字母（允许 punycode xn--），从而排除 3.14、v1.2 等
    let tld = labels.last().copied().unwrap_or("");
    if tld.len() < 2 {
        return false;
    }
    if tld.starts_with("xn--") {
        tld.len() > 4 && tld[4..].chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    } else {
        tld.chars().all(|c| c.is_ascii_alphabetic())
    }
}

impl Default for WebSearchPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for WebSearchPlugin {
    fn id(&self) -> &'static str {
        "web_search"
    }

    fn name(&self) -> &'static str {
        "网页搜索与快捷网址"
    }

    fn is_enabled(&self, config: &AppConfig) -> bool {
        config.plugins.web_search_enabled
    }

    fn query(&self, ctx: &QueryContext<'_>) -> Vec<SearchResult> {
        self.query_impl(ctx.trimmed, ctx.config)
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
        WebSearchPlugin::new().query(&ctx)
    }

    fn query_web(input: &str) -> Vec<SearchResult> {
        query_with_config(input, &AppConfig::default())
    }

    fn open_url_of(r: &SearchResult) -> &str {
        match &r.primary_action {
            ResultAction::OpenUrl { url } => url.as_str(),
            other => panic!("主动作应为 OpenUrl，实际为 {:?}", other),
        }
    }

    #[test]
    fn percent_encoding_utf8_and_spaces() {
        assert_eq!(WebSearchPlugin::percent_encode("hello world"), "hello%20world");
        assert_eq!(
            WebSearchPlugin::percent_encode("你好"),
            "%E4%BD%A0%E5%A5%BD"
        );
        assert_eq!(
            WebSearchPlugin::percent_encode("a+b&c=d/中文?"),
            "a%2Bb%26c%3Dd%2F%E4%B8%AD%E6%96%87%3F"
        );
        assert_eq!(WebSearchPlugin::percent_encode("AZaz09-_.~"), "AZaz09-_.~");
    }

    #[test]
    fn direct_urls_are_detected() {
        for (input, expected) in [
            ("https://example.com", "https://example.com"),
            ("http://localhost:3000/api?x=1", "http://localhost:3000/api?x=1"),
            ("example.com", "https://example.com"),
            ("docs.rs", "https://docs.rs"),
            (
                "example.com/path?q=1#frag",
                "https://example.com/path?q=1#frag",
            ),
            ("sub.domain.co.uk:8080/a", "https://sub.domain.co.uk:8080/a"),
            ("www.baidu.com", "https://www.baidu.com"),
        ] {
            let results = query_web(input);
            assert_eq!(results.len(), 1, "输入 {:?}", input);
            let r = &results[0];
            assert_eq!(open_url_of(r), expected);
            assert_eq!(r.icon, IconKey::BuiltIn(BuiltInIcon::Web));
            assert!(r.score >= 950);
        }
    }

    #[test]
    fn non_domain_inputs_are_not_direct_urls() {
        for input in [
            "hello",
            "3.14",
            "v1.2",
            "foo.c",
            "example",
            "example.com foo",
            "https://",
            "http://",
            "-bad.com",
            "bad-.com",
            "a..com",
            "example.com:abc",
        ] {
            let results = query_web(input);
            assert!(
                results.iter().all(|r| !matches!(
                    &r.primary_action,
                    ResultAction::OpenUrl { url } if url.contains("://") || input.starts_with("http")
                )),
                "输入 {:?} 不应识别为直达 URL，实际结果 {:?}",
                input,
                results
            );
        }
        assert!(query_web("hello").is_empty());
        assert!(query_web("3.14").is_empty());
        assert!(query_web("v1.2").is_empty());
        assert!(query_web("https://").is_empty());
    }

    #[test]
    fn search_engine_with_chinese_query_url_encoding() {
        let results = query_web("g 你好");
        assert_eq!(results.len(), 1);
        let r = &results[0];
        assert_eq!(
            open_url_of(r),
            "https://www.google.com/search?q=%E4%BD%A0%E5%A5%BD"
        );
        assert_eq!(r.score, 950);
        assert_eq!(r.icon, IconKey::BuiltIn(BuiltInIcon::Web));
        assert!(r.title.contains("Google"));
        assert!(r.title.contains("你好"));
        assert!(r.subtitle.contains("%E4%BD%A0%E5%A5%BD"));
    }

    #[test]
    fn search_engine_spaces_case_and_multiple_keywords() {
        let results = query_web("g hello world");
        assert_eq!(
            open_url_of(&results[0]),
            "https://www.google.com/search?q=hello%20world"
        );

        // 关键词大小写不敏感
        let results = query_web("G rust lang");
        assert_eq!(
            open_url_of(&results[0]),
            "https://www.google.com/search?q=rust%20lang"
        );

        let results = query_web("b 百度 搜索");
        assert_eq!(
            open_url_of(&results[0]),
            "https://www.baidu.com/s?wd=%E7%99%BE%E5%BA%A6%20%E6%90%9C%E7%B4%A2"
        );

        let results = query_web("gh tokio");
        assert_eq!(
            open_url_of(&results[0]),
            "https://github.com/search?q=tokio"
        );

        let results = query_web("bd rust");
        assert_eq!(
            open_url_of(&results[0]),
            "https://www.bing.com/search?q=rust"
        );
    }

    #[test]
    fn keyword_only_returns_completion_hint() {
        let results = query_web("g");
        assert_eq!(results.len(), 1);
        assert_eq!(
            results[0].primary_action,
            ResultAction::SetQueryText {
                text: "g ".to_string()
            }
        );
        assert_eq!(results[0].icon, IconKey::BuiltIn(BuiltInIcon::Web));

        let results = query_web("gh");
        assert_eq!(results.len(), 1);
        assert_eq!(
            results[0].primary_action,
            ResultAction::SetQueryText {
                text: "gh ".to_string()
            }
        );
    }

    #[test]
    fn shortcut_without_placeholder_matches_keyword_and_pinyin() {
        let mut cfg = AppConfig::default();
        cfg.web_shortcuts = vec![
            WebShortcut {
                keyword: "gh".into(),
                name: "GitHub".into(),
                url_template: "https://github.com".into(),
            },
            WebShortcut {
                keyword: "bl".into(),
                name: "哔哩哔哩".into(),
                url_template: "https://www.bilibili.com".into(),
            },
        ];

        // 精确关键词
        let results = query_with_config("gh", &cfg);
        assert_eq!(results.len(), 1);
        assert_eq!(open_url_of(&results[0]), "https://github.com");

        // 英文名称子串匹配
        let results = query_with_config("github", &cfg);
        assert_eq!(results.len(), 1);
        assert_eq!(open_url_of(&results[0]), "https://github.com");

        // 中文名称全拼
        let results = query_with_config("bilibili", &cfg);
        assert_eq!(results.len(), 1);
        assert_eq!(open_url_of(&results[0]), "https://www.bilibili.com");

        // 中文名称拼音首字母
        let results = query_with_config("blbl", &cfg);
        assert_eq!(results.len(), 1);
        assert_eq!(open_url_of(&results[0]), "https://www.bilibili.com");

        // 关键词精确命中
        let results = query_with_config("bl", &cfg);
        assert_eq!(results.len(), 1);
        assert_eq!(open_url_of(&results[0]), "https://www.bilibili.com");
    }

    #[test]
    fn direct_url_takes_priority_over_search_shortcuts() {
        // 不含空格时优先作为直达网址，不应拼接搜索引擎
        let results = query_web("g.com");
        assert_eq!(results.len(), 1);
        assert_eq!(open_url_of(&results[0]), "https://g.com");

        // 以关键词开头且输出的 URL 模板也正常
        let results = query_web("g example.com");
        assert_eq!(results.len(), 1);
        assert_eq!(
            open_url_of(&results[0]),
            "https://www.google.com/search?q=example.com"
        );
    }
}
