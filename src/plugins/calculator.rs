use crate::config::AppConfig;
use crate::core::model::{BuiltInIcon, IconKey, ResultAction, SearchResult};
use crate::plugins::{Plugin, QueryContext};

/// 支持自动识别的内置函数名（小写）
const FUNCTION_NAMES: &[&str] = &[
    "sqrt", "abs", "sin", "cos", "tan", "log", "ln", "pow", "round", "floor", "ceil", "min",
    "max",
];

/// 纯 Rust 递归下降数学计算器插件（支持 `=` 前缀及自动算式识别）
pub struct CalculatorPlugin;

impl CalculatorPlugin {
    pub fn new() -> Self {
        Self
    }

    /// 对数学表达式求值（供单元测试与插件复用）
    ///
    /// 支持：
    /// - 四则运算 `+ - * /`、取模 `%` 与右结合幂运算 `^`
    /// - 括号与一元正负号
    /// - 十进制小数、十六进制 `0x...`、二进制 `0b...`
    /// - 常量 `pi`、`e` 与常用数学函数
    pub fn evaluate(expr: &str) -> Result<f64, String> {
        let mut parser = Parser::new(expr);
        let value = parser.parse()?;
        if !value.is_finite() {
            return Err("结果不是有限数值（NaN 或无穷大）".into());
        }
        Ok(value)
    }

    /// 判断无 `=` 前缀的输入是否像数学表达式，避免干扰普通应用名称搜索
    fn looks_like_expression(input: &str) -> bool {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return false;
        }
        let lower = trimmed.to_ascii_lowercase();

        // 1. 含十六进制/二进制字面量（如 0xff、0b1010）
        if contains_radix_literal(&lower) {
            return true;
        }

        // 2. 含受支持的函数调用（如 sqrt(2)、pow(2,3)）
        if FUNCTION_NAMES
            .iter()
            .any(|name| contains_function_call(&lower, name))
        {
            return true;
        }

        // 3. 去掉开头的一元正负号后，必须仍包含二元运算符
        //    这样 `-42`、`123` 等纯数字不会自动触发，`-2^2`、`1+2` 会触发
        let chars: Vec<char> = lower.chars().collect();
        let mut i = 0usize;
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        while i < chars.len() && (chars[i] == '+' || chars[i] == '-') {
            i += 1;
            while i < chars.len() && chars[i].is_whitespace() {
                i += 1;
            }
        }
        chars[i..]
            .iter()
            .any(|c| matches!(c, '+' | '-' | '*' | '/' | '%' | '^'))
    }

    /// 将求值结果格式化为紧凑字符串：整数去掉 `.0`，小数最多保留 8 位并去除尾零
    fn format_number(value: f64) -> String {
        if value == 0.0 {
            return "0".to_string();
        }
        let rounded = value.round();
        if (value - rounded).abs() < 1e-9 {
            return format!("{:.0}", rounded);
        }
        let mut s = format!("{:.8}", value);
        if s.contains('.') {
            while s.ends_with('0') {
                s.pop();
            }
            if s.ends_with('.') {
                s.pop();
            }
        }
        if s == "-0" || s.is_empty() {
            "0".to_string()
        } else {
            s
        }
    }
}

/// 检查字符串中是否包含合法的十六进制或二进制字面量起始
fn contains_radix_literal(lower: &str) -> bool {
    let bytes = lower.as_bytes();
    for (idx, _) in lower.match_indices("0x").chain(lower.match_indices("0b")) {
        let before_ok = idx == 0 || !bytes[idx - 1].is_ascii_alphanumeric();
        if !before_ok {
            continue;
        }
        let after = &lower[idx + 2..];
        let has_digit = match bytes[idx + 1] {
            b'x' => after
                .chars()
                .next()
                .map(|c| c.is_ascii_hexdigit())
                .unwrap_or(false),
            b'b' => after
                .chars()
                .next()
                .map(|c| c == '0' || c == '1')
                .unwrap_or(false),
            _ => false,
        };
        if has_digit {
            return true;
        }
    }
    false
}

/// 检查字符串中是否出现 `name(` 形式的函数调用（允许函数名与括号间有空格）
fn contains_function_call(lower: &str, name: &str) -> bool {
    let bytes = lower.as_bytes();
    let mut search_from = 0usize;
    while let Some(rel) = lower[search_from..].find(name) {
        let idx = search_from + rel;
        let before_ok = idx == 0 || !bytes[idx - 1].is_ascii_alphanumeric();
        let after_idx = idx + name.len();
        let rest = lower[after_idx..].trim_start();
        if before_ok && rest.starts_with('(') {
            return true;
        }
        search_from = idx + 1;
        if search_from >= lower.len() {
            break;
        }
    }
    false
}

/// 递归下降解析器
struct Parser {
    chars: Vec<char>,
    pos: usize,
}

impl Parser {
    fn new(input: &str) -> Self {
        Self {
            chars: input.chars().collect(),
            pos: 0,
        }
    }

    fn parse(&mut self) -> Result<f64, String> {
        self.skip_ws();
        if self.pos >= self.chars.len() {
            return Err("表达式为空".into());
        }
        let value = self.parse_expr()?;
        self.skip_ws();
        if self.pos < self.chars.len() {
            return Err(format!("无法识别的字符 '{}'", self.chars[self.pos]));
        }
        Ok(value)
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn peek_at(&self, offset: usize) -> Option<char> {
        self.chars.get(self.pos + offset).copied()
    }

    fn advance(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += 1;
        Some(c)
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(c) if c.is_whitespace()) {
            self.pos += 1;
        }
    }

    /// expr := term (('+' | '-') term)*
    fn parse_expr(&mut self) -> Result<f64, String> {
        let mut value = self.parse_term()?;
        loop {
            self.skip_ws();
            match self.peek() {
                Some('+') => {
                    self.advance();
                    let rhs = self.parse_term()?;
                    value += rhs;
                    self.ensure_finite(value)?;
                }
                Some('-') => {
                    self.advance();
                    let rhs = self.parse_term()?;
                    value -= rhs;
                    self.ensure_finite(value)?;
                }
                _ => break,
            }
        }
        Ok(value)
    }

    /// term := unary (('*' | '/' | '%') unary)*
    fn parse_term(&mut self) -> Result<f64, String> {
        let mut value = self.parse_unary()?;
        loop {
            self.skip_ws();
            match self.peek() {
                Some('*') => {
                    self.advance();
                    let rhs = self.parse_unary()?;
                    value *= rhs;
                    self.ensure_finite(value)?;
                }
                Some('/') => {
                    self.advance();
                    let rhs = self.parse_unary()?;
                    if rhs == 0.0 {
                        return Err("除数不能为零".into());
                    }
                    value /= rhs;
                    self.ensure_finite(value)?;
                }
                Some('%') => {
                    self.advance();
                    let rhs = self.parse_unary()?;
                    if rhs == 0.0 {
                        return Err("取模运算的除数不能为零".into());
                    }
                    value %= rhs;
                    self.ensure_finite(value)?;
                }
                _ => break,
            }
        }
        Ok(value)
    }

    /// unary := ('+' | '-') unary | power
    fn parse_unary(&mut self) -> Result<f64, String> {
        self.skip_ws();
        match self.peek() {
            Some('+') => {
                self.advance();
                self.parse_unary()
            }
            Some('-') => {
                self.advance();
                let v = self.parse_unary()?;
                Ok(-v)
            }
            _ => self.parse_power(),
        }
    }

    /// power := primary ('^' unary)?   （右结合，且允许 2^-3）
    fn parse_power(&mut self) -> Result<f64, String> {
        let base = self.parse_primary()?;
        self.skip_ws();
        if self.peek() == Some('^') {
            self.advance();
            let exp = self.parse_unary()?;
            let result = base.powf(exp);
            self.ensure_finite(result)?;
            Ok(result)
        } else {
            Ok(base)
        }
    }

    /// primary := number | constant | function '(' args ')' | '(' expr ')'
    fn parse_primary(&mut self) -> Result<f64, String> {
        self.skip_ws();
        let Some(c) = self.peek() else {
            return Err("表达式意外结束".into());
        };

        if c == '(' {
            self.advance();
            let value = self.parse_expr()?;
            self.skip_ws();
            if self.advance() != Some(')') {
                return Err("缺少右括号 ')'".into());
            }
            return Ok(value);
        }

        if c == 'π' {
            self.advance();
            return Ok(std::f64::consts::PI);
        }

        if c.is_ascii_digit() || c == '.' {
            return self.parse_number();
        }

        if c.is_ascii_alphabetic() {
            return self.parse_identifier();
        }

        Err(format!("无法解析的字符 '{}'", c))
    }

    fn parse_number(&mut self) -> Result<f64, String> {
        // 十六进制 / 二进制字面量
        if self.peek() == Some('0') {
            match self.peek_at(1) {
                Some('x') | Some('X') => {
                    self.pos += 2;
                    let start = self.pos;
                    while matches!(self.peek(), Some(c) if c.is_ascii_hexdigit()) {
                        self.pos += 1;
                    }
                    if self.pos == start {
                        return Err("十六进制字面量缺少数字".into());
                    }
                    let text: String = self.chars[start..self.pos].iter().collect();
                    let value = u128::from_str_radix(&text, 16)
                        .map_err(|_| format!("十六进制数值过大: 0x{}", text))?;
                    return Ok(value as f64);
                }
                Some('b') | Some('B') => {
                    self.pos += 2;
                    let start = self.pos;
                    while matches!(self.peek(), Some('0') | Some('1')) {
                        self.pos += 1;
                    }
                    if self.pos == start {
                        return Err("二进制字面量缺少数字".into());
                    }
                    let text: String = self.chars[start..self.pos].iter().collect();
                    let value = u128::from_str_radix(&text, 2)
                        .map_err(|_| format!("二进制数值过大: 0b{}", text))?;
                    return Ok(value as f64);
                }
                _ => {}
            }
        }

        // 十进制数（支持 `.5` 与 `5.`，并兼容科学计数法 1e3）
        let start = self.pos;
        let mut digit_count = 0usize;
        while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
            self.pos += 1;
            digit_count += 1;
        }
        if self.peek() == Some('.') {
            self.pos += 1;
            while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
                self.pos += 1;
                digit_count += 1;
            }
        }
        if digit_count == 0 {
            return Err("无效的数字".into());
        }

        // 可选科学计数法指数部分（必须后跟数字）
        if matches!(self.peek(), Some('e') | Some('E')) {
            let next = self.peek_at(1);
            let next2 = self.peek_at(2);
            let exp_ok = match next {
                Some(d) if d.is_ascii_digit() => true,
                Some('+') | Some('-') => matches!(next2, Some(d) if d.is_ascii_digit()),
                _ => false,
            };
            if exp_ok {
                self.pos += 1;
                if matches!(self.peek(), Some('+') | Some('-')) {
                    self.pos += 1;
                }
                while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
                    self.pos += 1;
                }
            }
        }

        let text: String = self.chars[start..self.pos].iter().collect();
        text.parse::<f64>()
            .map_err(|_| format!("无效的数字: {}", text))
    }

    fn parse_identifier(&mut self) -> Result<f64, String> {
        let start = self.pos;
        while matches!(self.peek(), Some(c) if c.is_ascii_alphanumeric() || c == '_') {
            self.pos += 1;
        }
        let ident: String = self.chars[start..self.pos].iter().collect();
        let lower = ident.to_ascii_lowercase();

        // 常量
        match lower.as_str() {
            "pi" => return Ok(std::f64::consts::PI),
            "e" => return Ok(std::f64::consts::E),
            _ => {}
        }

        // 函数调用
        self.skip_ws();
        if self.peek() != Some('(') {
            return Err(format!("未知标识符: {}", ident));
        }
        self.advance(); // 消耗 '('
        let mut args = Vec::new();
        self.skip_ws();
        if self.peek() == Some(')') {
            self.advance();
        } else {
            loop {
                let arg = self.parse_expr()?;
                args.push(arg);
                self.skip_ws();
                match self.peek() {
                    Some(',') => {
                        self.advance();
                    }
                    Some(')') => {
                        self.advance();
                        break;
                    }
                    _ => return Err(format!("函数 {} 缺少右括号 ')'", lower)),
                }
            }
        }

        self.eval_function(&lower, &args)
    }

    fn eval_function(&self, name: &str, args: &[f64]) -> Result<f64, String> {
        let expect_args = |n: usize| -> Result<(), String> {
            if args.len() != n {
                Err(format!("函数 {} 需要 {} 个参数", name, n))
            } else {
                Ok(())
            }
        };

        let result = match name {
            "sqrt" => {
                expect_args(1)?;
                if args[0] < 0.0 {
                    return Err("sqrt 的参数不能为负数".into());
                }
                args[0].sqrt()
            }
            "abs" => {
                expect_args(1)?;
                args[0].abs()
            }
            "sin" => {
                expect_args(1)?;
                args[0].sin()
            }
            "cos" => {
                expect_args(1)?;
                args[0].cos()
            }
            "tan" => {
                expect_args(1)?;
                args[0].tan()
            }
            "log" => {
                expect_args(1)?;
                if args[0] <= 0.0 {
                    return Err("log 的参数必须大于 0".into());
                }
                args[0].log10()
            }
            "ln" => {
                expect_args(1)?;
                if args[0] <= 0.0 {
                    return Err("ln 的参数必须大于 0".into());
                }
                args[0].ln()
            }
            "pow" => {
                expect_args(2)?;
                args[0].powf(args[1])
            }
            "round" => {
                expect_args(1)?;
                args[0].round()
            }
            "floor" => {
                expect_args(1)?;
                args[0].floor()
            }
            "ceil" => {
                expect_args(1)?;
                args[0].ceil()
            }
            "min" => {
                expect_args(2)?;
                args[0].min(args[1])
            }
            "max" => {
                expect_args(2)?;
                args[0].max(args[1])
            }
            _ => return Err(format!("未知函数: {}", name)),
        };
        self.ensure_finite(result)?;
        Ok(result)
    }

    fn ensure_finite(&self, value: f64) -> Result<(), String> {
        if value.is_finite() {
            Ok(())
        } else {
            Err("结果不是有限数值（NaN 或无穷大）".into())
        }
    }
}

impl Default for CalculatorPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for CalculatorPlugin {
    fn id(&self) -> &'static str {
        "calculator"
    }

    fn name(&self) -> &'static str {
        "计算器"
    }

    fn is_enabled(&self, config: &AppConfig) -> bool {
        config.plugins.calculator_enabled
    }

    fn query(&self, ctx: &QueryContext<'_>) -> Vec<SearchResult> {
        let trimmed = ctx.trimmed.trim();
        if trimmed.is_empty() {
            return Vec::new();
        }

        // 1. 显式 `=` 前缀：只要表达式合法即触发
        let (expr, prefixed) = if let Some(rest) = trimmed.strip_prefix('=') {
            let e = rest.trim();
            if e.is_empty() {
                return Vec::new();
            }
            (e, true)
        } else {
            // 2. 无前缀自动识别：必须含运算符/函数/十六进制且不是纯数字或普通单词
            if !Self::looks_like_expression(trimmed) {
                return Vec::new();
            }
            (trimmed, false)
        };

        let Ok(value) = Self::evaluate(expr) else {
            return Vec::new();
        };

        let result_text = Self::format_number(value);
        let score = if prefixed { 990 } else { 955 };
        let subtitle = format!("{} = {}", expr, result_text);

        vec![SearchResult {
            id: format!("calculator:{}", expr),
            plugin_id: "calculator",
            title: result_text.clone(),
            subtitle,
            icon: IconKey::BuiltIn(BuiltInIcon::Calculator),
            score,
            matched_indices: Vec::new(),
            require_confirm: false,
            primary_action: ResultAction::CopyText {
                text: result_text,
            },
            secondary_actions: Vec::new(),
        }]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::frecency::FrecencyStore;
    use crate::indexer::AppCatalog;

    fn query_calc(input: &str) -> Vec<SearchResult> {
        let cfg = AppConfig::default();
        let catalog = AppCatalog::default();
        let frecency = FrecencyStore::default();
        let ctx = QueryContext {
            raw: input,
            trimmed: input.trim(),
            config: &cfg,
            catalog: &catalog,
            frecency: &frecency,
        };
        CalculatorPlugin::new().query(&ctx)
    }

    #[test]
    fn basic_arithmetic_and_precedence() {
        assert_eq!(CalculatorPlugin::evaluate("1+2*3").unwrap(), 7.0);
        assert_eq!(CalculatorPlugin::evaluate("(1+2)*3").unwrap(), 9.0);
        assert_eq!(CalculatorPlugin::evaluate("10 - 4 / 2").unwrap(), 8.0);
        assert_eq!(CalculatorPlugin::evaluate("10 % 3").unwrap(), 1.0);
        assert_eq!(CalculatorPlugin::evaluate("2^3^2").unwrap(), 512.0);
        assert_eq!(CalculatorPlugin::evaluate("-2^2").unwrap(), -4.0);
        assert_eq!(CalculatorPlugin::evaluate("(-2)^2").unwrap(), 4.0);
        assert_eq!(CalculatorPlugin::evaluate("2^-3").unwrap(), 0.125);
        assert_eq!(CalculatorPlugin::evaluate("++5").unwrap(), 5.0);
        assert_eq!(CalculatorPlugin::evaluate("--5").unwrap(), 5.0);
    }

    #[test]
    fn decimals_hex_binary_and_constants() {
        assert!((CalculatorPlugin::evaluate("0.1 + 0.2").unwrap() - 0.3).abs() < 1e-12);
        assert_eq!(CalculatorPlugin::evaluate(".5 * 4").unwrap(), 2.0);
        assert_eq!(CalculatorPlugin::evaluate("0xff").unwrap(), 255.0);
        assert_eq!(CalculatorPlugin::evaluate("0x10 + 1").unwrap(), 17.0);
        assert_eq!(CalculatorPlugin::evaluate("0b1010").unwrap(), 10.0);
        assert_eq!(CalculatorPlugin::evaluate("0B11 * 2").unwrap(), 6.0);
        assert!((CalculatorPlugin::evaluate("pi").unwrap() - std::f64::consts::PI).abs() < 1e-12);
        assert!((CalculatorPlugin::evaluate("e").unwrap() - std::f64::consts::E).abs() < 1e-12);
        assert!((CalculatorPlugin::evaluate("2 * pi").unwrap() - std::f64::consts::TAU).abs() < 1e-12);
    }

    #[test]
    fn functions_and_nested_calls() {
        assert_eq!(CalculatorPlugin::evaluate("sqrt(16)").unwrap(), 4.0);
        assert_eq!(CalculatorPlugin::evaluate("abs(-3.5)").unwrap(), 3.5);
        assert!((CalculatorPlugin::evaluate("sin(pi/2)").unwrap() - 1.0).abs() < 1e-12);
        assert!((CalculatorPlugin::evaluate("cos(0)").unwrap() - 1.0).abs() < 1e-12);
        assert!(CalculatorPlugin::evaluate("tan(0)").unwrap().abs() < 1e-12);
        assert!((CalculatorPlugin::evaluate("log(100)").unwrap() - 2.0).abs() < 1e-12);
        assert!((CalculatorPlugin::evaluate("ln(e)").unwrap() - 1.0).abs() < 1e-12);
        assert_eq!(CalculatorPlugin::evaluate("pow(2, 10)").unwrap(), 1024.0);
        assert_eq!(CalculatorPlugin::evaluate("round(2.6)").unwrap(), 3.0);
        assert_eq!(CalculatorPlugin::evaluate("floor(2.9)").unwrap(), 2.0);
        assert_eq!(CalculatorPlugin::evaluate("ceil(2.1)").unwrap(), 3.0);
        assert_eq!(CalculatorPlugin::evaluate("min(3, 7)").unwrap(), 3.0);
        assert_eq!(CalculatorPlugin::evaluate("max(3, 7)").unwrap(), 7.0);
        assert_eq!(CalculatorPlugin::evaluate("max(3, min(8, 5))").unwrap(), 5.0);
        assert_eq!(CalculatorPlugin::evaluate("SQRT(9)").unwrap(), 3.0);
    }

    #[test]
    fn errors_on_zero_division_and_non_finite() {
        assert!(CalculatorPlugin::evaluate("1/0").is_err());
        assert!(CalculatorPlugin::evaluate("0/0").is_err());
        assert!(CalculatorPlugin::evaluate("5 % 0").is_err());
        assert!(CalculatorPlugin::evaluate("sqrt(-1)").is_err());
        assert!(CalculatorPlugin::evaluate("ln(-1)").is_err());
        assert!(CalculatorPlugin::evaluate("log(0)").is_err());
        assert!(CalculatorPlugin::evaluate("(-1)^0.5").is_err());
        assert!(CalculatorPlugin::evaluate("1e308 * 10").is_err());
        assert!(CalculatorPlugin::evaluate("").is_err());
        assert!(CalculatorPlugin::evaluate("1+").is_err());
        assert!(CalculatorPlugin::evaluate("(1+2").is_err());
        assert!(CalculatorPlugin::evaluate("sqrt(1,2)").is_err());
        assert!(CalculatorPlugin::evaluate("foo(1)").is_err());
        assert!(CalculatorPlugin::evaluate("0x").is_err());
    }

    #[test]
    fn format_number_trims_decimals() {
        assert_eq!(CalculatorPlugin::format_number(3.0), "3");
        assert_eq!(CalculatorPlugin::format_number(-0.0), "0");
        assert_eq!(CalculatorPlugin::format_number(2.5000000001), "2.5");
        assert_eq!(CalculatorPlugin::format_number(1.0 / 3.0), "0.33333333");
        assert_eq!(CalculatorPlugin::format_number(0.1 + 0.2), "0.3");
        assert_eq!(CalculatorPlugin::format_number(1e-12), "0");
    }

    #[test]
    fn plugin_prefix_trigger_and_result_fields() {
        let results = query_calc("= 1 + 2 * 3");
        assert_eq!(results.len(), 1);
        let r = &results[0];
        assert_eq!(r.title, "7");
        assert_eq!(r.subtitle, "1 + 2 * 3 = 7");
        assert!(r.score >= 950);
        assert_eq!(r.icon, IconKey::BuiltIn(BuiltInIcon::Calculator));
        assert_eq!(
            r.primary_action,
            ResultAction::CopyText { text: "7".into() }
        );
        assert!(!r.require_confirm);

        let results = query_calc("=pi");
        assert_eq!(results.len(), 1);
        assert!(results[0].title.starts_with("3.14159265"));
    }

    #[test]
    fn auto_detect_operators_functions_hex_only() {
        assert_eq!(query_calc("2+3*4").len(), 1);
        assert_eq!(query_calc("2+3*4")[0].title, "14");
        assert_eq!(query_calc("sqrt(16)").len(), 1);
        assert_eq!(query_calc("0xff").len(), 1);
        assert_eq!(query_calc("0b101").len(), 1);
        assert_eq!(query_calc("2^10").len(), 1);

        // 纯数字、普通单词与常量不应自动触发
        assert!(query_calc("123").is_empty());
        assert!(query_calc("3.14").is_empty());
        assert!(query_calc("-42").is_empty());
        assert!(query_calc("notepad").is_empty());
        assert!(query_calc("pi").is_empty());
        assert!(query_calc("e").is_empty());
        assert!(query_calc("calc").is_empty());
        assert!(query_calc("chrome.exe").is_empty());
        // 无效表达式不产生结果
        assert!(query_calc("=1/0").is_empty());
        assert!(query_calc("2+").is_empty());
        assert!(query_calc("=").is_empty());
    }
}
