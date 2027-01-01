/// 字符级大小写不敏感比较
fn char_eq_ci(a: char, b: char) -> bool {
    a == b || a.to_lowercase().eq(b.to_lowercase())
}

/// 大小写不敏感的前缀匹配，返回前缀之后的剩余文本（按字符边界安全切分）
pub(crate) fn strip_prefix_ci<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let p = prefix.trim();
    if p.is_empty() {
        return None;
    }

    let mut iter = text.char_indices();
    let mut end = 0usize;
    for pc in p.chars() {
        let (idx, tc) = iter.next()?;
        if !char_eq_ci(tc, pc) {
            return None;
        }
        end = idx + tc.len_utf8();
    }
    Some(&text[end..])
}

/// 独占前缀匹配：命中时返回去除前缀后的查询文本
///
/// - 字母/数字型前缀（如 `f`、`ev`、`w`）要求其后紧跟空白，避免误伤普通搜索词；
/// - 符号型前缀（如 `>`）允许紧跟命令文本。
pub(crate) fn exclusive_prefix<'a>(raw: &'a str, prefix: &str) -> Option<&'a str> {
    let p = prefix.trim();
    if p.is_empty() {
        return None;
    }

    let text = raw.trim_start();
    let rest = strip_prefix_ci(text, p)?;

    let needs_separator = p.chars().last().is_some_and(|c| c.is_alphanumeric());
    if needs_separator {
        let separated = rest.chars().next().is_some_and(|c| c.is_whitespace());
        if !separated {
            return None;
        }
    }

    Some(rest.trim())
}
