//! Text clean-up that runs entirely on this Mac: pure functions, no interface.

use std::borrow::Cow;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextOp {
    JoinLines,
    TrimSpaces,
    SpaceCjk,
    Upper,
    Lower,
    Title,
}

impl TextOp {
    pub const ALL: [Self; 6] = [
        Self::JoinLines,
        Self::TrimSpaces,
        Self::SpaceCjk,
        Self::Upper,
        Self::Lower,
        Self::Title,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::JoinLines => "合并换行",
            Self::TrimSpaces => "去多余空格",
            Self::SpaceCjk => "中英空格",
            Self::Upper => "大写",
            Self::Lower => "小写",
            Self::Title => "首字母大写",
        }
    }

    pub fn apply(self, text: &str) -> String {
        match self {
            Self::JoinLines => join_lines(text),
            Self::TrimSpaces => trim_spaces(text),
            Self::SpaceCjk => space_cjk(text),
            Self::Upper => text.to_uppercase(),
            Self::Lower => text.to_lowercase(),
            Self::Title => title_case(text),
        }
    }
}

/// The part of a result worth showing before it is used: from just before the first change.
pub fn preview(original: &str, result: &str) -> String {
    const BEFORE: usize = 14;
    const LENGTH: usize = 160;
    // Marks that belong to the character in front of them.
    let joins = |c: char| {
        matches!(u32::from(c),
            0x0300..=0x036F | 0x200D | 0x20E3 | 0xFE00..=0xFE0F | 0x1F3FB..=0x1F3FF | 0xE0020..=0xE007F)
    };
    let chars: Vec<char> = result.chars().collect();
    let same = original
        .chars()
        .zip(&chars)
        .take_while(|(a, b)| a == *b)
        .count();
    let mut start = same.saturating_sub(BEFORE);
    while start > 0 && (joins(chars[start.min(chars.len() - 1)]) || chars[start - 1] == '\u{200D}')
    {
        start -= 1;
    }
    let mut text = String::new();
    if start > 0 {
        text.push('…');
    }
    text.extend(chars.iter().skip(start).take(LENGTH));
    if chars.len() > start + LENGTH {
        text.push('…');
    }
    text.trim().to_owned()
}

/// Han and kana: scripts written without spaces between words.
fn is_cjk(c: char) -> bool {
    matches!(u32::from(c),
        0x3040..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0x20000..=0x323AF)
        || matches!(c, '々' | '〇')
}

/// Punctuation that carries its own space.
fn is_wide_mark(c: char) -> bool {
    matches!(u32::from(c), 0x3001..=0x303F | 0xFF01..=0xFF65)
}

fn is_latin(c: char) -> bool {
    c.is_alphanumeric() && !is_cjk(c) && !is_wide_mark(c)
}

fn normal_breaks(text: &str) -> Cow<'_, str> {
    if text.contains(['\r', '\u{2028}', '\u{2029}', '\u{0B}']) {
        text.replace("\r\n", "\n")
            .replace(['\r', '\u{2028}', '\u{2029}', '\u{0B}'], "\n")
            .into()
    } else {
        text.into()
    }
}

/// A line that starts an item of its own: a bullet, `1.`, `(2)`, `三、`.
fn starts_item(line: &str) -> bool {
    let line = line.trim_start();
    let mut chars = line.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if matches!(first, '•' | '◦' | '▪' | '●' | '○' | '■' | '□' | '‣') {
        return true;
    }
    if matches!(first, '-' | '*' | '+' | '–' | '·') {
        return chars.next().is_some_and(char::is_whitespace);
    }
    if first == '#' {
        return line.trim_start_matches('#').starts_with(' ');
    }
    let numeral = |c: char| c.is_ascii_digit() || "一二三四五六七八九十".contains(c);
    let (body, bracket) = match line.strip_prefix(['(', '（']) {
        Some(rest) => (rest, true),
        None => (line, false),
    };
    let rest = body.trim_start_matches(numeral);
    if rest.len() == body.len() || body.len() - rest.len() > 9 {
        return false;
    }
    if bracket {
        return rest.starts_with([')', '）']);
    }
    let mut marks = rest.chars();
    match marks.next() {
        Some('、' | '．') => true,
        Some('.' | ')' | '）') => marks.next().is_none_or(|c| !c.is_ascii_digit() && c != '.'),
        _ => false,
    }
}

fn append_line(out: &mut String, line: &str) {
    let Some(next) = line.chars().next() else {
        return;
    };
    let mut tail = out.chars().rev();
    let (last, before) = (tail.next(), tail.next());
    let Some(last) = last else {
        out.push_str(line);
        return;
    };
    if last == '\u{AD}' {
        out.pop();
    } else if last == '-' && before.is_some_and(char::is_alphabetic) && next.is_lowercase() {
        // A word broken at the end of a printed line.
        out.pop();
    } else if !(is_cjk(last) || is_wide_mark(last) || is_cjk(next) || is_wide_mark(next)) {
        out.push(' ');
    }
    out.push_str(line);
}

/// Undo hard-wrapped lines. Blank lines and list items still separate.
fn join_lines(text: &str) -> String {
    let text = normal_breaks(text);
    // A selection that ends with its line break must not swallow the next paragraph.
    let body = text.trim_matches('\n');
    if body.trim().is_empty() {
        return text.into_owned();
    }
    let lead = text.len() - text.trim_start_matches('\n').len();
    let tail = text.len() - text.trim_end_matches('\n').len();
    let mut paragraphs: Vec<String> = Vec::new();
    let mut blank = false;
    for line in body.split('\n') {
        if line.trim().is_empty() {
            blank = true;
            continue;
        }
        let item = starts_item(line);
        match paragraphs.last_mut() {
            Some(last) if !blank && !item => append_line(last, line.trim()),
            Some(_) => {
                let mut start = String::from(if blank { "\n\n" } else { "\n" });
                start.push_str(if item { line.trim_end() } else { line.trim() });
                paragraphs.push(start);
            }
            None => paragraphs.push(line.trim_end().to_owned()),
        }
        blank = false;
    }
    format!(
        "{}{}{}",
        "\n".repeat(lead),
        paragraphs.concat(),
        "\n".repeat(tail)
    )
}

/// One space where there were several, none at the ends of lines, one blank line at most.
fn trim_spaces(text: &str) -> String {
    let text = normal_breaks(text);
    let mut out = String::with_capacity(text.len());
    let mut blanks = 0;
    for (i, line) in text.split('\n').enumerate() {
        let mut clean = String::with_capacity(line.len());
        let mut gap: Option<char> = None;
        for c in line.chars() {
            if matches!(c, '\u{200B}' | '\u{FEFF}' | '\u{2060}') {
                continue;
            }
            if c.is_whitespace() {
                gap = Some(if gap.is_none() && c == '\u{3000}' {
                    c
                } else {
                    ' '
                });
                continue;
            }
            if let Some(space) = gap.take() {
                if !clean.is_empty() {
                    clean.push(space);
                }
            }
            clean.push(c);
        }
        blanks = if clean.is_empty() { blanks + 1 } else { 0 };
        if blanks > 1 && i > 1 {
            continue;
        }
        if i > 0 {
            out.push('\n');
        }
        out.push_str(&clean);
    }
    out
}

/// One space between Chinese and Latin words or digits. Links and paths are left alone.
fn space_cjk(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + text.len() / 8);
    let mut last: Option<char> = None;
    let mut guarded = false;
    for (at, c) in text.char_indices() {
        if c.is_whitespace() || is_wide_mark(c) {
            guarded = false;
        } else if !guarded {
            let rest = &text[at..];
            let fresh = last.is_none_or(char::is_whitespace);
            guarded = rest.starts_with("://")
                || fresh
                    && (rest.starts_with('/')
                        || rest.starts_with("~/")
                        || rest.starts_with("\\\\"));
        }
        if !guarded && last.is_some_and(|l| is_cjk(l) && is_latin(c) || is_latin(l) && is_cjk(c)) {
            out.push(' ');
        }
        out.push(c);
        last = Some(c);
    }
    out
}

/// Capitalize each word. Names that carry capitals of their own (iPhone, NASA) stay.
fn title_case(text: &str) -> String {
    let shouting = !text.chars().any(char::is_lowercase);
    let mut out = String::with_capacity(text.len());
    let mut word = String::new();
    let finish = |word: &mut String, out: &mut String| {
        let mut chars = word.chars();
        if let Some(first) = chars.next() {
            let rest = chars.as_str();
            if shouting {
                out.extend(first.to_uppercase());
                out.push_str(&rest.to_lowercase());
            } else if rest.chars().any(char::is_uppercase) {
                out.push_str(word);
            } else {
                out.extend(first.to_uppercase());
                out.push_str(rest);
            }
        }
        word.clear();
    };
    for c in text.chars() {
        if c.is_alphanumeric() || !word.is_empty() && matches!(c, '\'' | '’') {
            word.push(c);
        } else {
            finish(&mut word, &mut out);
            out.push(c);
        }
    }
    finish(&mut word, &mut out);
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Count {
    /// Chinese by the character, everything else by the word.
    pub words: usize,
    /// Every character except line breaks.
    pub chars: usize,
    pub lines: usize,
}

impl Count {
    pub fn of(text: &str) -> Self {
        let text = normal_breaks(text);
        let mut count = Self {
            words: 0,
            chars: 0,
            lines: text.trim_end_matches('\n').split('\n').count(),
        };
        let mut in_word = false;
        let mut chars = text.chars().peekable();
        while let Some(c) = chars.next() {
            count.chars += usize::from(c != '\n');
            if is_cjk(c) {
                count.words += 1;
                in_word = false;
            } else if is_latin(c) {
                count.words += usize::from(!in_word);
                in_word = true;
            } else {
                // 3.14, don't and well-known are one word each.
                in_word = in_word
                    && matches!(c, '\'' | '’' | '-' | '.' | '_' | '@')
                    && chars.peek().is_some_and(|&next| is_latin(next));
            }
        }
        count
    }

    pub fn label(self) -> String {
        let mut label = format!("{} 字 · {} 字符", self.words, self.chars);
        if self.lines > 1 {
            label.push_str(&format!(" · {} 行", self.lines));
        }
        label
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_preview_starts_near_the_first_change() {
        assert_eq!(preview("hello", "HELLO"), "HELLO");
        assert_eq!(preview("第一行\n第二行", "第一行第二行"), "第一行第二行");
        let long = "字".repeat(300);
        let result = preview(&format!("{long}a b"), &format!("{long}A b"));
        assert_eq!(result, format!("…{}A b", "字".repeat(14)));
        let result = preview(&"a".repeat(400), &"A".repeat(400));
        assert_eq!(result.chars().count(), 161);
        assert!(result.ends_with('…'));
        // A family or a skin tone is never cut in half.
        let family = "👨\u{200D}👩\u{200D}👧";
        let text = format!("{}{family}{}", "字".repeat(9), "字".repeat(12));
        let result = preview(&format!("{text}x"), &format!("{text}X"));
        assert!(result.starts_with(&format!("…{family}")), "{result}");
        // Only spaces at the end went away.
        assert_eq!(preview("好的  ", "好的"), "好的");
        assert_eq!(preview("x", ""), "");
    }

    fn check(op: TextOp, cases: &[(&str, &str)]) {
        for (input, expected) in cases {
            let once = op.apply(input);
            assert_eq!(&once, expected, "{op:?} on {input:?}");
            assert_eq!(op.apply(&once), once, "{op:?} is not settled on {input:?}");
        }
    }

    #[test]
    fn wrapped_lines_join_and_paragraphs_and_lists_stay() {
        check(
            TextOp::JoinLines,
            &[
                (
                    "在书店里，\n我们找到\n一本书。",
                    "在书店里，我们找到一本书。",
                ),
                ("a quick\nbrown fox", "a quick brown fox"),
                ("an exam-\nple of it", "an example of it"),
                ("the well-\nKnown", "the well- Known"),
                (
                    "第一段\r\n第一段续\r\n\r\n\r\n第二段",
                    "第一段第一段续\n\n第二段",
                ),
                (
                    "- 苹果\n- 梨\n  很甜\n1. 一\n2) 二\n三、三",
                    "- 苹果\n- 梨很甜\n1. 一\n2) 二\n三、三",
                ),
                ("版本\n1.5 发布", "版本1.5 发布"),
                ("（1）甲\n（2）乙", "（1）甲\n（2）乙"),
                ("整段选中\n带换行\n", "整段选中带换行\n"),
                ("👩‍👩‍👧\nok", "👩‍👩‍👧 ok"),
                ("\n", "\n"),
                ("", ""),
            ],
        );
    }

    #[test]
    fn extra_spaces_go_and_single_ones_stay() {
        check(
            TextOp::TrimSpaces,
            &[
                ("  a   b\t\tc  ", "a b c"),
                ("张三 李四", "张三 李四"),
                ("甲\u{3000}乙\u{3000}\u{3000}丙", "甲\u{3000}乙 丙"),
                ("a\u{A0}b\u{200B}c", "a bc"),
                ("一 \n\n\n\n 二\n", "一\n\n二\n"),
                ("👩‍👩‍👧  x", "👩‍👩‍👧 x"),
                ("", ""),
            ],
        );
    }

    #[test]
    fn chinese_and_latin_get_one_space_outside_links_and_paths() {
        check(
            TextOp::SpaceCjk,
            &[
                ("用Rust写的App有3个", "用 Rust 写的 App 有 3 个"),
                ("已经 有 space", "已经 有 space"),
                ("你好，World！", "你好，World！"),
                (
                    "看https://a.com/中文b页 然后go吧",
                    "看 https://a.com/中文b页 然后 go 吧",
                ),
                ("写信给me@a.com吧", "写信给 me@a.com 吧"),
                ("/Users/郭a/文件1.txt 在a里", "/Users/郭a/文件1.txt 在 a 里"),
                ("好👍ok", "好👍ok"),
            ],
        );
    }

    #[test]
    fn case_changes_leave_chinese_and_names_alone() {
        check(TextOp::Upper, &[("abc 中文 é", "ABC 中文 É")]);
        check(TextOp::Lower, &[("ABC 中文", "abc 中文")]);
        check(
            TextOp::Title,
            &[
                ("the iPhone isn't from NASA", "The iPhone Isn't From NASA"),
                ("HELLO WORLD", "Hello World"),
                ("well-known 中文", "Well-Known 中文"),
            ],
        );
    }

    #[test]
    fn counts_follow_each_script() {
        let count = Count::of("我有3.14个 well-known apples，don't.\n第二行\n");
        assert_eq!((count.words, count.lines), (10, 2));
        assert_eq!(Count::of("ab\n").chars, 2);
        assert_eq!(Count::of("你好").label(), "2 字 · 2 字符");
    }
}
