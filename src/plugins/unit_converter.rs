use crate::config::AppConfig;
use crate::core::model::{BuiltInIcon, IconKey, ResultAction, SearchResult};
use crate::plugins::{Plugin, QueryContext};

/// 单位类别
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Category {
    Length,
    Mass,
    Temperature,
    Data,
    Speed,
    Time,
    Area,
    Volume,
}

/// 温度计量单位
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TempScale {
    Celsius,
    Fahrenheit,
    Kelvin,
}

/// 解析后的单位定义
#[derive(Debug, Clone, Copy)]
struct UnitDef {
    category: Category,
    /// 线性单位相对基准单位的倍率（温度单位不使用该字段）
    factor: f64,
    temp: Option<TempScale>,
}

impl UnitDef {
    fn linear(category: Category, factor: f64) -> Self {
        Self {
            category,
            factor,
            temp: None,
        }
    }

    fn temperature(scale: TempScale) -> Self {
        Self {
            category: Category::Temperature,
            factor: 1.0,
            temp: Some(scale),
        }
    }
}

/// 中英文双语单位换算插件（长度/质量/温度/存储/速度/时间/面积/体积）
pub struct UnitConverterPlugin;

impl UnitConverterPlugin {
    pub fn new() -> Self {
        Self
    }

    /// 尝试解析并执行换算，返回 `(结果数值字符串, 完整可读说明)`
    pub fn convert(input: &str) -> Option<(String, String)> {
        Self::convert_internal(input).map(|(value, desc, _)| (value, desc))
    }

    /// 内部换算流程：额外返回目标单位文本，供插件结果标题使用
    fn convert_internal(input: &str) -> Option<(String, String, String)> {
        let input = input.trim();
        if input.is_empty() {
            return None;
        }

        // 1. 提取开头的数值，剩余部分为单位与连接词
        let (num_text, rest) = split_leading_number(input)?;
        let value: f64 = num_text.parse().ok()?;
        if !value.is_finite() {
            return None;
        }

        let rest_norm = normalize_text(rest.trim_start());
        if rest_norm.is_empty() {
            return None;
        }

        // 2. 在“源单位 + 连接词 + 目标单位”中寻找合法切分
        let (from_token, to_token) = find_unit_split(&rest_norm)?;
        let from = resolve_unit(&from_token)?;
        let to = resolve_unit(&to_token)?;
        if from.category != to.category {
            return None;
        }

        // 3. 执行换算并校验结果有限
        let converted = match from.category {
            Category::Temperature => {
                let from_scale = from.temp?;
                let to_scale = to.temp?;
                convert_temperature(value, from_scale, to_scale)
            }
            _ => value * from.factor / to.factor,
        };
        if !converted.is_finite() {
            return None;
        }

        let result_text = format_result(converted);
        let desc = format!("{} {} = {} {}", num_text, from_token, result_text, to_token);
        Some((result_text, desc, to_token))
    }
}

/// 拆分开头数值（支持正负号与小数），返回 `(数值文本, 剩余文本)`
fn split_leading_number(input: &str) -> Option<(&str, &str)> {
    let s = input.trim_start();
    if s.is_empty() {
        return None;
    }
    let bytes = s.as_bytes();
    let mut pos = 0usize;

    if bytes[pos] == b'+' || bytes[pos] == b'-' {
        pos += 1;
    }

    let digits_start = pos;
    while pos < bytes.len() && bytes[pos].is_ascii_digit() {
        pos += 1;
    }
    let mut has_digit = pos > digits_start;

    if pos < bytes.len() && bytes[pos] == b'.' {
        pos += 1;
        let frac_start = pos;
        while pos < bytes.len() && bytes[pos].is_ascii_digit() {
            pos += 1;
        }
        if pos > frac_start {
            has_digit = true;
        }
    }

    if !has_digit {
        return None;
    }
    Some((&s[..pos], &s[pos..]))
}

/// 统一大小写并归一化常见符号（平方、摄氏度、华氏度、度数符号）
fn normalize_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.trim().chars() {
        match ch {
            '²' => out.push('2'),
            '㎡' => out.push_str("m2"),
            '℃' => out.push('c'),
            '℉' => out.push('f'),
            '°' => {}
            _ => out.push(ch.to_ascii_lowercase()),
        }
    }
    out
}

/// 去掉空白并归一化为单位键
fn unit_key(raw: &str) -> String {
    normalize_text(raw)
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect()
}

/// 查找“源单位 / 连接词 / 目标单位”切分，要求两侧均为已知单位且属于同一类别
fn find_unit_split(rest_norm: &str) -> Option<(String, String)> {
    // 多字符中文连接词优先，避免 `换算成` 被 `换算` 截断
    const DELIMS: &[&str] = &[
        "换算成", "转换成", "换算为", "转换为", "换算", "转换", "->", "=>", "to", "in", "转",
        "成", "到", "=",
    ];

    let indices: Vec<usize> = rest_norm.char_indices().map(|(i, _)| i).collect();
    for i in indices {
        for delim in DELIMS {
            if !rest_norm[i..].starts_with(delim) {
                continue;
            }
            // 英文单词连接词（to / in）要求两侧为非字母数字边界，避免截断 min、inch 等单位
            if delim.chars().all(|c| c.is_ascii_alphabetic()) {
                let prev_is_alnum = rest_norm[..i]
                    .chars()
                    .next_back()
                    .map(|c| c.is_ascii_alphanumeric())
                    .unwrap_or(false);
                let next_is_alnum = rest_norm[i + delim.len()..]
                    .chars()
                    .next()
                    .map(|c| c.is_ascii_alphanumeric())
                    .unwrap_or(false);
                if prev_is_alnum || next_is_alnum {
                    continue;
                }
            }

            let left = rest_norm[..i].trim();
            let right = rest_norm[i + delim.len()..].trim();
            if left.is_empty() || right.is_empty() {
                continue;
            }
            let Some(from) = resolve_unit(left) else {
                continue;
            };
            let Some(to) = resolve_unit(right) else {
                continue;
            };
            if from.category == to.category {
                return Some((left.to_string(), right.to_string()));
            }
        }
    }
    None
}

/// 将单位别名解析为规范单位定义（支持中英文、大小写不敏感、常见缩写）
fn resolve_unit(raw: &str) -> Option<UnitDef> {
    let key = unit_key(raw);
    if key.is_empty() {
        return None;
    }
    let def = match key.as_str() {
        // ==================== 长度（基准：米） ====================
        "mm" | "毫米" | "公厘" => UnitDef::linear(Category::Length, 0.001),
        "cm" | "厘米" | "公分" => UnitDef::linear(Category::Length, 0.01),
        "m" | "米" | "公尺" => UnitDef::linear(Category::Length, 1.0),
        "km" | "千米" | "公里" => UnitDef::linear(Category::Length, 1000.0),
        "in" | "inch" | "inches" | "英寸" => UnitDef::linear(Category::Length, 0.0254),
        "ft" | "foot" | "feet" | "英尺" => UnitDef::linear(Category::Length, 0.3048),
        "yd" | "yard" | "yards" | "码" => UnitDef::linear(Category::Length, 0.9144),
        "mi" | "mile" | "miles" | "英里" => UnitDef::linear(Category::Length, 1609.344),

        // ==================== 重量（基准：千克） ====================
        "mg" | "毫克" => UnitDef::linear(Category::Mass, 1e-6),
        "g" | "克" => UnitDef::linear(Category::Mass, 0.001),
        "kg" | "千克" | "公斤" => UnitDef::linear(Category::Mass, 1.0),
        "t" | "吨" | "公吨" => UnitDef::linear(Category::Mass, 1000.0),
        "jin" | "斤" => UnitDef::linear(Category::Mass, 0.5),
        "oz" | "ounce" | "ounces" | "盎司" => UnitDef::linear(Category::Mass, 0.028349523125),
        "lb" | "lbs" | "pound" | "pounds" | "磅" => UnitDef::linear(Category::Mass, 0.45359237),

        // ==================== 温度（特殊仿射换算） ====================
        "c" | "摄氏度" | "摄氏" => UnitDef::temperature(TempScale::Celsius),
        "f" | "华氏度" | "华氏" => UnitDef::temperature(TempScale::Fahrenheit),
        "k" | "开尔文" | "开氏" => UnitDef::temperature(TempScale::Kelvin),

        // ==================== 数据存储（基准：字节，按 1024 进制） ====================
        "b" | "byte" | "bytes" | "字节" => UnitDef::linear(Category::Data, 1.0),
        "kb" | "kib" | "千字节" => UnitDef::linear(Category::Data, 1024.0),
        "mb" | "mib" | "兆字节" => UnitDef::linear(Category::Data, 1024.0 * 1024.0),
        "gb" | "gib" | "吉字节" | "千兆字节" => {
            UnitDef::linear(Category::Data, 1024.0 * 1024.0 * 1024.0)
        }
        "tb" | "tib" | "太字节" => {
            UnitDef::linear(Category::Data, 1024.0 * 1024.0 * 1024.0 * 1024.0)
        }

        // ==================== 速度（基准：米/秒） ====================
        "m/s" | "米/秒" | "米每秒" => UnitDef::linear(Category::Speed, 1.0),
        "km/h" | "km/hr" | "kph" | "公里/小时" | "千米/小时" | "公里每小时" | "千米每小时" => {
            UnitDef::linear(Category::Speed, 1.0 / 3.6)
        }
        "mph" | "mile/h" | "英里/小时" | "英里每小时" => {
            UnitDef::linear(Category::Speed, 0.44704)
        }
        "kn" | "knot" | "knots" | "节" => UnitDef::linear(Category::Speed, 1852.0 / 3600.0),

        // ==================== 时间（基准：秒） ====================
        "ms" | "毫秒" => UnitDef::linear(Category::Time, 0.001),
        "s" | "sec" | "secs" | "second" | "seconds" | "秒" => {
            UnitDef::linear(Category::Time, 1.0)
        }
        "min" | "mins" | "minute" | "minutes" | "分" | "分钟" => {
            UnitDef::linear(Category::Time, 60.0)
        }
        "h" | "hr" | "hrs" | "hour" | "hours" | "小时" | "时" => {
            UnitDef::linear(Category::Time, 3600.0)
        }
        "d" | "day" | "days" | "天" | "日" => UnitDef::linear(Category::Time, 86400.0),

        // ==================== 面积（基准：平方米） ====================
        "mm2" | "平方毫米" => UnitDef::linear(Category::Area, 1e-6),
        "cm2" | "平方厘米" => UnitDef::linear(Category::Area, 1e-4),
        "m2" | "平方米" | "平米" | "平方公尺" => UnitDef::linear(Category::Area, 1.0),
        "km2" | "平方公里" | "平方千米" => UnitDef::linear(Category::Area, 1e6),
        "ft2" | "sqft" | "平方英尺" => UnitDef::linear(Category::Area, 0.09290304),
        "acre" | "acres" | "英亩" => UnitDef::linear(Category::Area, 4046.8564224),
        "ha" | "hectare" | "公顷" => UnitDef::linear(Category::Area, 10_000.0),
        "mu" | "亩" => UnitDef::linear(Category::Area, 2000.0 / 3.0),

        // ==================== 体积（基准：升） ====================
        "ml" | "milliliter" | "millilitre" | "毫升" => UnitDef::linear(Category::Volume, 0.001),
        "l" | "liter" | "litre" | "升" | "公升" => UnitDef::linear(Category::Volume, 1.0),
        "gal" | "gallon" | "gallons" | "加仑" => UnitDef::linear(Category::Volume, 3.785411784),
        "m3" | "立方米" => UnitDef::linear(Category::Volume, 1000.0),

        _ => return None,
    };
    Some(def)
}

/// 温度换算：先归一到摄氏度再转换到目标单位
fn convert_temperature(value: f64, from: TempScale, to: TempScale) -> f64 {
    if from == to {
        return value;
    }
    let celsius = match from {
        TempScale::Celsius => value,
        TempScale::Fahrenheit => (value - 32.0) * 5.0 / 9.0,
        TempScale::Kelvin => value - 273.15,
    };
    match to {
        TempScale::Celsius => celsius,
        TempScale::Fahrenheit => celsius * 9.0 / 5.0 + 32.0,
        TempScale::Kelvin => celsius + 273.15,
    }
}

/// 格式化换算结果：近整数不带小数，其余最多保留 8 位小数并去除尾零
fn format_result(value: f64) -> String {
    if value == 0.0 {
        return "0".to_string();
    }
    let rounded = value.round();
    let tolerance = 1e-9 * value.abs().max(1.0);
    if (value - rounded).abs() <= tolerance {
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

impl Default for UnitConverterPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for UnitConverterPlugin {
    fn id(&self) -> &'static str {
        "unit_converter"
    }

    fn name(&self) -> &'static str {
        "单位换算"
    }

    fn is_enabled(&self, config: &AppConfig) -> bool {
        config.plugins.unit_converter_enabled
    }

    fn query(&self, ctx: &QueryContext<'_>) -> Vec<SearchResult> {
        let input = ctx.trimmed.trim();
        if input.is_empty() {
            return Vec::new();
        }
        let Some((result_text, desc, target_token)) = Self::convert_internal(input) else {
            return Vec::new();
        };

        vec![SearchResult {
            id: format!("unit:{}", input),
            plugin_id: "unit_converter",
            title: format!("{} {}", result_text, target_token),
            subtitle: desc,
            icon: IconKey::BuiltIn(BuiltInIcon::UnitConverter),
            score: 930,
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

    fn value_of(input: &str) -> f64 {
        let (text, _) = UnitConverterPlugin::convert(input)
            .unwrap_or_else(|| panic!("应能解析换算: {}", input));
        text.parse::<f64>()
            .unwrap_or_else(|_| panic!("结果不是合法数值: {} -> {}", input, text))
    }

    fn query_unit(input: &str) -> Vec<SearchResult> {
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
        UnitConverterPlugin::new().query(&ctx)
    }

    #[test]
    fn length_conversions() {
        assert!((value_of("100km to mi") - 62.13711922).abs() < 1e-4);
        assert!((value_of("1 km to m") - 1000.0).abs() < 1e-9);
        assert!((value_of("1m to cm") - 100.0).abs() < 1e-9);
        assert!((value_of("12 英寸 to 厘米") - 30.48).abs() < 1e-6);
        assert!((value_of("1 mi -> km") - 1.609344).abs() < 1e-6);
        assert!((value_of("3 ft to in") - 36.0).abs() < 1e-9);
        assert!((value_of("10 yd to ft") - 30.0).abs() < 1e-9);
        // 中文单位名与连接词
        assert!((value_of("2公里转米") - 2000.0).abs() < 1e-9);
        assert!((value_of("5米换算成厘米") - 500.0).abs() < 1e-9);
    }

    #[test]
    fn mass_conversions() {
        assert!((value_of("1 kg to g") - 1000.0).abs() < 1e-9);
        assert!((value_of("10公斤转磅") - 22.04622622).abs() < 1e-4);
        assert!((value_of("1 斤 to 克") - 500.0).abs() < 1e-9);
        assert!((value_of("2 t to kg") - 2000.0).abs() < 1e-9);
        assert!((value_of("16 oz to lb") - 1.0).abs() < 1e-9);
        assert!((value_of("1磅 to 盎司") - 16.0).abs() < 1e-3);
    }

    #[test]
    fn temperature_conversions() {
        assert!((value_of("25c to f") - 77.0).abs() < 1e-9);
        assert!((value_of("37摄氏度转华氏度") - 98.6).abs() < 1e-6);
        assert!((value_of("100 c to f") - 212.0).abs() < 1e-9);
        assert!((value_of("0 c to k") - 273.15).abs() < 1e-9);
        assert!((value_of("273.15 k to c") - 0.0).abs() < 1e-9);
        assert!((value_of("-40c to f") - (-40.0)).abs() < 1e-9);
        assert!((value_of("212 f in c") - 100.0).abs() < 1e-9);
        assert!((value_of("32华氏度转摄氏度") - 0.0).abs() < 1e-9);
        assert!((value_of("300 k to f") - 80.33).abs() < 1e-6);
    }

    #[test]
    fn data_storage_binary_conversions() {
        assert!((value_of("1024 mb to gb") - 1.0).abs() < 1e-9);
        assert!((value_of("1 gb to mb") - 1024.0).abs() < 1e-9);
        assert!((value_of("1 kb to b") - 1024.0).abs() < 1e-9);
        assert!((value_of("2048 mb to gb") - 2.0).abs() < 1e-9);
        assert!((value_of("1 gb to kib") - 1048576.0).abs() < 1e-6);
        assert!((value_of("1 tb to gb") - 1024.0).abs() < 1e-9);
        assert!((value_of("1024字节 to kb") - 1.0).abs() < 1e-9);
        assert!((value_of("2 gib to mib") - 2048.0).abs() < 1e-6);
    }

    #[test]
    fn speed_time_area_volume_conversions() {
        assert!((value_of("120km/h to m/s") - 33.33333333).abs() < 1e-4);
        assert!((value_of("36 km/h to m/s") - 10.0).abs() < 1e-3);
        assert!((value_of("60 mph to km/h") - 96.56064).abs() < 1e-4);
        assert!((value_of("1 knot to km/h") - 1.852).abs() < 1e-6);

        assert!((value_of("1 h to min") - 60.0).abs() < 1e-9);
        assert!((value_of("2 天 to 小时") - 48.0).abs() < 1e-9);
        assert!((value_of("500 ms to s") - 0.5).abs() < 1e-9);
        assert!((value_of("90分钟 to 小时") - 1.5).abs() < 1e-9);

        assert!((value_of("1 km2 to m2") - 1_000_000.0).abs() < 1e-3);
        assert!((value_of("1 亩 to 平方米") - 666.66666667).abs() < 1e-3);
        assert!((value_of("1 acre to sqft") - 43560.0).abs() < 1e-2);

        assert!((value_of("1 l to ml") - 1000.0).abs() < 1e-9);
        assert!((value_of("1 gal to l") - 3.785411784).abs() < 1e-6);
        assert!((value_of("500毫升 to 升") - 0.5).abs() < 1e-9);
    }

    #[test]
    fn invalid_inputs_return_none() {
        assert!(UnitConverterPlugin::convert("").is_none());
        assert!(UnitConverterPlugin::convert("hello world").is_none());
        assert!(UnitConverterPlugin::convert("100").is_none());
        assert!(UnitConverterPlugin::convert("100 km").is_none());
        assert!(UnitConverterPlugin::convert("100 km to kg").is_none());
        assert!(UnitConverterPlugin::convert("100 xyz to km").is_none());
        assert!(UnitConverterPlugin::convert("abc km to m").is_none());
        assert!(UnitConverterPlugin::convert("10 min").is_none());
        // 非换算查询不应产生结果
        assert!(query_unit("notepad").is_empty());
    }

    #[test]
    fn plugin_result_fields_and_description() {
        let results = query_unit("100km to mi");
        assert_eq!(results.len(), 1);
        let r = &results[0];
        assert_eq!(r.score, 930);
        assert_eq!(r.icon, IconKey::BuiltIn(BuiltInIcon::UnitConverter));
        assert!(r.title.ends_with(" mi"));
        assert!(r.subtitle.starts_with("100 km = "));
        assert!(r.subtitle.ends_with(" mi"));
        match &r.primary_action {
            ResultAction::CopyText { text } => {
                assert!(text.parse::<f64>().is_ok());
                assert!(r.title.starts_with(text));
            }
            other => panic!("主动作应为 CopyText，实际为 {:?}", other),
        }
    }

    #[test]
    fn whitespace_and_variants() {
        // 多种连接词写法
        assert!((value_of("1 kg to g") - 1000.0).abs() < 1e-9);
        assert!((value_of("1 kg in g") - 1000.0).abs() < 1e-9);
        assert!((value_of("1 kg -> g") - 1000.0).abs() < 1e-9);
        assert!((value_of("1 kg => g") - 1000.0).abs() < 1e-9);
        assert!((value_of("1 公斤换算 克") - 1000.0).abs() < 1e-9);
        assert!((value_of("1 公斤 换算成 克") - 1000.0).abs() < 1e-9);
        assert!((value_of("  1.5   km   to   m  ") - 1500.0).abs() < 1e-9);
        // 单位大小写
        assert!((value_of("1 GB to MB") - 1024.0).abs() < 1e-9);
        assert!((value_of("100 MB TO GB") - 0.09765625).abs() < 1e-6);
    }
}
