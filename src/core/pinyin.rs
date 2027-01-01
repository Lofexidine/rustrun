use pinyin::ToPinyinMulti;

/// 预计算的单字符拼音与原字符单元
#[derive(Debug, Clone)]
struct CharUnit {
    /// 原字符的小写形式
    raw_lower: char,
    /// 该字符对应的全部去重拼音（非汉字为空）
    pinyins: Vec<&'static str>,
    /// 是否处于单词边界（用于英文驼峰/空格/下划线首字母匹配）
    is_word_start: bool,
}

/// 预编译字符串的拼音检索索引，内存紧凑且支持毫秒级重复匹配
#[derive(Debug, Clone)]
pub struct PinyinIndex {
    units: Vec<CharUnit>,
    raw_lower_str: String,
}

/// 拼音/模糊匹配结果
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchResult {
    /// 匹配得分（越高越相关）
    pub score: i32,
    /// 原字符串中命中的字符下标（Unicode char 序号，升序且去重）
    pub matched_indices: Vec<usize>,
}

/// 相同输入只做一次空白过滤与大小写转换。
pub(crate) struct PreparedQuery {
    chars: Vec<char>,
    compact: String,
}

impl PreparedQuery {
    pub(crate) fn new(query: &str) -> Self {
        let chars: Vec<_> = query
            .chars()
            .filter(|c| !c.is_whitespace())
            .map(|c| c.to_ascii_lowercase())
            .collect();
        let compact = chars.iter().collect();
        Self { chars, compact }
    }
}

impl PinyinIndex {
    /// 从原始标题/别名构建预计算拼音索引
    pub fn new(text: &str) -> Self {
        let mut units = Vec::with_capacity(text.chars().count());
        let mut raw_lower_str = String::with_capacity(text.len());
        let mut prev_char: Option<char> = None;

        for ch in text.chars() {
            let lower = ch.to_ascii_lowercase();
            raw_lower_str.push(lower);

            let is_word_start = match prev_char {
                None => true,
                Some(p) => {
                    // 分隔符后、大小写驼峰切换、或中英文切换均视为词边界
                    !p.is_alphanumeric()
                        || (p.is_ascii_lowercase() && ch.is_ascii_uppercase())
                        || (p.is_ascii() != ch.is_ascii())
                }
            };

            let mut pinyins = Vec::new();
            if !ch.is_ascii() {
                if let Some(multi) = ch.to_pinyin_multi() {
                    for py in multi {
                        let plain = py.plain();
                        if !plain.is_empty() && !pinyins.contains(&plain) {
                            pinyins.push(plain);
                        }
                    }
                }
            }

            units.push(CharUnit {
                raw_lower: lower,
                pinyins,
                is_word_start,
            });
            prev_char = Some(ch);
        }

        Self {
            units,
            raw_lower_str,
        }
    }

    /// 对用户输入的查询串执行全拼 / 首字母 / 多音字 / 混合 / 驼峰 / 模糊匹配
    pub fn match_query(&self, query: &str) -> Option<MatchResult> {
        self.match_prepared(&PreparedQuery::new(query))
    }

    pub(crate) fn match_prepared(&self, query: &PreparedQuery) -> Option<MatchResult> {
        let q_chars = &query.chars;
        if q_chars.is_empty() {
            return None;
        }

        // 1. 快速路径：原字符串精确或连续子串命中（中文或英文直接命中）
        if let Some(byte_pos) = self.raw_lower_str.find(&query.compact) {
            let start_char = self.raw_lower_str[..byte_pos].chars().count();
            let q_len = q_chars.len();
            let matched_indices: Vec<usize> = (start_char..start_char + q_len).collect();
            let mut score = 600 + (q_len as i32) * 18;
            if start_char == 0 {
                score += 220;
                if q_len == self.units.len() {
                    score += 300; // 完全匹配
                }
            } else if self.units[start_char].is_word_start {
                score += 100;
            }
            // 短标题略微加分，优先展示更精准的项
            score -= (self.units.len() as i32).min(40);
            return Some(MatchResult {
                score,
                matched_indices,
            });
        }

        // 2. 通用多音字全拼 + 首字母 + 中英混合 + 驼峰子序列匹配
        // 采用带剪枝的深度优先搜索寻找最高分路径（标题通常 <= 64 字符，速度在微秒级）
        let mut best_score = i32::MIN;
        let mut best_indices: Vec<usize> = Vec::new();
        let mut cur_indices: Vec<usize> = Vec::with_capacity(q_chars.len());
        let mut steps = 0usize;

        // 限制最大搜索步数，防止极端超长文件名导致卡顿
        const MAX_STEPS: usize = 4096;

        self.dfs_match(
            q_chars,
            0,
            0,
            None,
            0,
            &mut cur_indices,
            &mut best_score,
            &mut best_indices,
            &mut steps,
            MAX_STEPS,
        );

        if best_score == i32::MIN {
            return None;
        }

        // 对标题长度做轻微惩罚，让更紧凑的结果排在前面
        let final_score = best_score - (self.units.len() as i32).min(40);
        Some(MatchResult {
            score: final_score,
            matched_indices: best_indices,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn dfs_match(
        &self,
        q: &[char],
        qi: usize,
        ui: usize,
        last_matched_ui: Option<usize>,
        score: i32,
        cur_indices: &mut Vec<usize>,
        best_score: &mut i32,
        best_indices: &mut Vec<usize>,
        steps: &mut usize,
        max_steps: usize,
    ) {
        if *steps >= max_steps {
            return;
        }
        *steps += 1;

        if qi == q.len() {
            // 额外奖励从头开始或覆盖完整词的匹配
            let mut total = score;
            if cur_indices.first() == Some(&0) {
                total += 120;
            }
            if total > *best_score {
                *best_score = total;
                *best_indices = cur_indices.clone();
            }
            return;
        }

        if ui >= self.units.len() {
            return;
        }

        let remaining_q = q.len() - qi;

        for idx in ui..self.units.len() {
            // 剩余字符如果全是 ASCII 且少于剩余查询长度，早停剪枝
            let unit = &self.units[idx];
            let gap_penalty = match last_matched_ui {
                None => -(idx as i32) * 4,
                Some(prev) => {
                    let gap = idx.saturating_sub(prev + 1) as i32;
                    if gap == 0 {
                        35 // 连续命中加分
                    } else {
                        -gap * 8
                    }
                }
            };

            // 情况 A：直接字符匹配（ASCII 或原汉字）
            if unit.raw_lower == q[qi] {
                let mut gain = 50 + gap_penalty;
                if unit.is_word_start {
                    gain += 45;
                }
                cur_indices.push(idx);
                self.dfs_match(
                    q,
                    qi + 1,
                    idx + 1,
                    Some(idx),
                    score + gain,
                    cur_indices,
                    best_score,
                    best_indices,
                    steps,
                    max_steps,
                );
                cur_indices.pop();
            }

            // 情况 B：汉字多音字匹配（支持首字母、拼音前缀与完整全拼）
            if !unit.pinyins.is_empty() && q[qi].is_ascii_lowercase() {
                // 记录已经尝试过的消费长度，避免多音字同前缀重复展开
                let mut tried_lens = [false; 8];
                for &py in &unit.pinyins {
                    let py_bytes = py.as_bytes();
                    let max_match = py_bytes.len().min(remaining_q);
                    let mut matched_len = 0usize;
                    while matched_len < max_match
                        && py_bytes[matched_len] == (q[qi + matched_len] as u8)
                    {
                        matched_len += 1;
                    }
                    if matched_len == 0 {
                        continue;
                    }

                    // 优先尝试完整拼音匹配、再尝试首字母（及合理前缀，如 "wxin" 中 "w"+"xin"）
                    // 只枚举两种关键切分：最大前缀匹配（含全拼）与单首字母匹配
                    let candidates = if matched_len == 1 {
                        [1usize, 0]
                    } else {
                        [matched_len, 1]
                    };

                    for len in candidates {
                        if len == 0 || len >= tried_lens.len() || tried_lens[len] {
                            continue;
                        }
                        // 非首字母且非全拼的部分前缀，仅允许在查询末尾（用户正在输入最后一个字的拼音前缀，如 "weix"）
                        let is_full_py = len == py_bytes.len();
                        let is_initial = len == 1;
                        let is_query_tail = qi + len == q.len();
                        if !is_full_py && !is_initial && !is_query_tail {
                            continue;
                        }
                        tried_lens[len] = true;

                        let bonus = if is_full_py {
                            95 + (len as i32) * 16
                        } else if is_initial {
                            75
                        } else {
                            80 + (len as i32) * 10
                        };

                        cur_indices.push(idx);
                        self.dfs_match(
                            q,
                            qi + len,
                            idx + 1,
                            Some(idx),
                            score + bonus + gap_penalty,
                            cur_indices,
                            best_score,
                            best_indices,
                            steps,
                            max_steps,
                        );
                        cur_indices.pop();
                    }
                }
            }
        }
    }
}

/// 便捷函数：直接对单个文本执行匹配（适用于动态少量条目，如窗口标题）
pub fn match_text(text: &str, query: &str) -> Option<MatchResult> {
    PinyinIndex::new(text).match_query(query)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn match_full_pinyin_and_initials() {
        let idx = PinyinIndex::new("微信");
        let r1 = idx.match_query("wx").expect("首字母应命中");
        assert_eq!(r1.matched_indices, vec![0, 1]);

        let r2 = idx.match_query("weixin").expect("全拼应命中");
        assert_eq!(r2.matched_indices, vec![0, 1]);
        assert!(r2.score >= r1.score);

        let r3 = idx.match_query("weix").expect("拼音前缀应命中");
        assert_eq!(r3.matched_indices, vec![0, 1]);
    }

    #[test]
    fn match_polyphones() {
        let music = PinyinIndex::new("网易云音乐");
        assert!(music.match_query("wyyyy").is_some());
        assert!(music.match_query("yinyue").is_some());
        assert!(music.match_query("yy").is_some());

        let happy = PinyinIndex::new("快乐");
        assert!(happy.match_query("kl").is_some());
        assert!(happy.match_query("kuaile").is_some());

        let chongqing = PinyinIndex::new("重庆");
        assert!(chongqing.match_query("cq").is_some());
        assert!(chongqing.match_query("chongqing").is_some());
    }

    #[test]
    fn match_mixed_and_camelcase() {
        let idx = PinyinIndex::new("微信客户端");
        assert!(idx.match_query("微x").is_some());
        assert!(idx.match_query("wxin").is_some());

        let vsc = PinyinIndex::new("Visual Studio Code");
        let res = vsc.match_query("vsc").expect("驼峰首字母应命中");
        assert_eq!(res.matched_indices, vec![0, 7, 14]);
    }

    #[test]
    fn exact_chinese_beats_fuzzy() {
        let a = PinyinIndex::new("计算器");
        let b = PinyinIndex::new("网络计算工具器");
        let sa = a.match_query("计算器").unwrap().score;
        let sb = b.match_query("计算器").unwrap().score;
        assert!(sa > sb);
    }
}
