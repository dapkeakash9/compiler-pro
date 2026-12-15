use cpui::Color;
use std::collections::BTreeSet;
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenKind {
    Normal,
    Keyword,
    Type,
    Meta,
    MetaHeader,
    StringLit,
    Number,
    Comment,
    Operator,
}

#[derive(Clone, Debug)]
pub struct TokenSpan {
    pub range: Range<usize>,
    pub kind: TokenKind,
}

#[derive(Clone, Copy, Debug)]
pub struct SyntaxPalette {
    pub normal: Color,
    pub keyword: Color,
    pub ty: Color,
    pub meta: Color,
    pub meta_header: Color,
    pub string_lit: Color,
    pub number: Color,
    pub comment: Color,
    pub operator: Color,
}

impl SyntaxPalette {
    pub fn for_theme(dark: bool) -> Self {
        if dark {
            Self {
                normal: Color::hex(0xe2e8f0),
                keyword: Color::hex(0x60a5fa),
                ty: Color::hex(0x38bdf8),
                meta: Color::hex(0xc084fc),
                meta_header: Color::hex(0xfca5a5),
                string_lit: Color::hex(0xfb7185),
                number: Color::hex(0x34d399),
                comment: Color::hex(0x6ee7b7),
                operator: Color::hex(0xcbd5e1),
            }
        } else {
            Self {
                normal: Color::hex(0x0f172a),
                keyword: Color::hex(0x2563eb),
                ty: Color::hex(0x2563eb),
                meta: Color::hex(0x9333ea),
                meta_header: Color::hex(0xa31515),
                string_lit: Color::hex(0xb91c1c),
                number: Color::hex(0x059669),
                comment: Color::hex(0x16a34a),
                operator: Color::hex(0x475569),
            }
        }
    }

    pub fn color_of(self, kind: TokenKind) -> Color {
        match kind {
            TokenKind::Normal => self.normal,
            TokenKind::Keyword => self.keyword,
            TokenKind::Type => self.ty,
            TokenKind::Meta => self.meta,
            TokenKind::MetaHeader => self.meta_header,
            TokenKind::StringLit => self.string_lit,
            TokenKind::Number => self.number,
            TokenKind::Comment => self.comment,
            TokenKind::Operator => self.operator,
        }
    }
}

fn is_keyword(word: &str) -> bool {
    matches!(
        word,
        "auto"
            | "break"
            | "case"
            | "const"
            | "continue"
            | "default"
            | "do"
            | "else"
            | "enum"
            | "extern"
            | "for"
            | "goto"
            | "if"
            | "inline"
            | "register"
            | "restrict"
            | "return"
            | "sizeof"
            | "static"
            | "struct"
            | "switch"
            | "typedef"
            | "union"
            | "volatile"
            | "while"
            | "class"
            | "namespace"
            | "using"
            | "public"
            | "private"
            | "protected"
            | "template"
            | "typename"
            | "virtual"
            | "override"
            | "final"
            | "new"
            | "delete"
            | "try"
            | "catch"
            | "throw"
            | "constexpr"
            | "consteval"
            | "constinit"
            | "noexcept"
            | "explicit"
            | "friend"
            | "operator"
            | "this"
            | "static_cast"
            | "dynamic_cast"
            | "const_cast"
            | "reinterpret_cast"
            | "true"
            | "false"
            | "nullptr"
            | "NULL"
            | "EOF"
    )
}

fn is_type_word(word: &str) -> bool {
    matches!(
        word,
        "void"
            | "char"
            | "short"
            | "int"
            | "long"
            | "float"
            | "double"
            | "signed"
            | "unsigned"
            | "bool"
            | "size_t"
            | "ssize_t"
            | "ptrdiff_t"
            | "intptr_t"
            | "uintptr_t"
            | "int8_t"
            | "int16_t"
            | "int32_t"
            | "int64_t"
            | "uint8_t"
            | "uint16_t"
            | "uint32_t"
            | "uint64_t"
            | "FILE"
            | "string"
            | "vector"
            | "map"
            | "unordered_map"
            | "set"
            | "unordered_set"
            | "pair"
            | "tuple"
            | "array"
            | "deque"
            | "queue"
            | "stack"
            | "unique_ptr"
            | "shared_ptr"
            | "wchar_t"
            | "char16_t"
            | "char32_t"
    )
}

pub fn tokenize_line(line: &str, in_block_comment: &mut bool) -> Vec<TokenSpan> {
    let mut tokens = Vec::new();
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut i = 0;

    while i < len {
        if *in_block_comment {
            let start = i;
            if let Some(rel) = line[i..].find("*/") {
                i += rel + 2;
                *in_block_comment = false;
            } else {
                i = len;
            }
            tokens.push(TokenSpan {
                range: start..i,
                kind: TokenKind::Comment,
            });
            continue;
        }

        // Preprocessor line at first non-whitespace
        if i == 0 {
            let ws_end = bytes
                .iter()
                .position(|&b| b != b' ' && b != b'\t')
                .unwrap_or(len);
            if ws_end < len && bytes[ws_end] == b'#' {
                if ws_end > 0 {
                    tokens.push(TokenSpan {
                        range: 0..ws_end,
                        kind: TokenKind::Normal,
                    });
                }
                // Find directive name
                let mut dir_end = ws_end + 1;
                while dir_end < len && (bytes[dir_end] == b' ' || bytes[dir_end] == b'\t') {
                    dir_end += 1;
                }
                while dir_end < len && (bytes[dir_end].is_ascii_alphanumeric() || bytes[dir_end] == b'_') {
                    dir_end += 1;
                }
                tokens.push(TokenSpan {
                    range: ws_end..dir_end,
                    kind: TokenKind::Meta,
                });
                i = dir_end;
                // Check for <header.h> or "header.h" on #include
                let dir_slice = line[ws_end..dir_end].trim();
                if dir_slice.ends_with("include") {
                    while i < len && (bytes[i] == b' ' || bytes[i] == b'\t') {
                        i += 1;
                    }
                    if i > dir_end {
                        tokens.push(TokenSpan {
                            range: dir_end..i,
                            kind: TokenKind::Normal,
                        });
                    }
                    if i < len && (bytes[i] == b'<' || bytes[i] == b'"') {
                        let close = if bytes[i] == b'<' { b'>' } else { b'"' };
                        let start = i;
                        i += 1;
                        while i < len && bytes[i] != close {
                            i += 1;
                        }
                        if i < len {
                            i += 1;
                        }
                        tokens.push(TokenSpan {
                            range: start..i,
                            kind: TokenKind::MetaHeader,
                        });
                    }
                }
                continue;
            }
        }

        let b = bytes[i];

        // Line comment
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            tokens.push(TokenSpan {
                range: i..len,
                kind: TokenKind::Comment,
            });
            break;
        }

        // Block comment start
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            let start = i;
            i += 2;
            if let Some(rel) = line[i..].find("*/") {
                i += rel + 2;
            } else {
                i = len;
                *in_block_comment = true;
            }
            tokens.push(TokenSpan {
                range: start..i,
                kind: TokenKind::Comment,
            });
            continue;
        }

        // String or char literal
        if b == b'"' || b == b'\'' {
            let quote = b;
            let start = i;
            i += 1;
            while i < len {
                if bytes[i] == b'\\' {
                    i = (i + 2).min(len);
                    continue;
                }
                if bytes[i] == quote {
                    i += 1;
                    break;
                }
                i += 1;
            }
            tokens.push(TokenSpan {
                range: start..i,
                kind: TokenKind::StringLit,
            });
            continue;
        }

        // Number literal
        if b.is_ascii_digit()
            || (b == b'.' && i + 1 < len && bytes[i + 1].is_ascii_digit())
        {
            let start = i;
            i += 1;
            while i < len
                && (bytes[i].is_ascii_alphanumeric()
                    || bytes[i] == b'.'
                    || bytes[i] == b'_'
                    || bytes[i] == b'\'')
            {
                if matches!(bytes[i], b'e' | b'E' | b'p' | b'P')
                    && i + 1 < len
                    && matches!(bytes[i + 1], b'+' | b'-')
                {
                    i += 2;
                    continue;
                }
                i += 1;
            }
            tokens.push(TokenSpan {
                range: start..i,
                kind: TokenKind::Number,
            });
            continue;
        }

        // Identifier / keyword / type
        if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            i += 1;
            while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let word = &line[start..i];
            let kind = if is_keyword(word) {
                TokenKind::Keyword
            } else if is_type_word(word) {
                TokenKind::Type
            } else {
                TokenKind::Normal
            };
            tokens.push(TokenSpan {
                range: start..i,
                kind,
            });
            continue;
        }

        // Operators
        if matches!(
            b,
            b'+' | b'-'
                | b'*'
                | b'/'
                | b'%'
                | b'='
                | b'!'
                | b'<'
                | b'>'
                | b'&'
                | b'|'
                | b'^'
                | b'~'
                | b'?'
                | b':'
        ) {
            let start = i;
            i += 1;
            while i < len
                && matches!(
                    bytes[i],
                    b'+' | b'-' | b'=' | b'<' | b'>' | b'&' | b'|' | b':'
                )
            {
                i += 1;
            }
            tokens.push(TokenSpan {
                range: start..i,
                kind: TokenKind::Operator,
            });
            continue;
        }

        // Whitespace, punctuation, non-ASCII UTF-8
        let start = i;
        let ch = line[i..].chars().next().unwrap();
        i += ch.len_utf8();
        if let Some(last) = tokens.last_mut()
            && last.kind == TokenKind::Normal
            && last.range.end == start
        {
            last.range.end = i;
        } else {
            tokens.push(TokenSpan {
                range: start..i,
                kind: TokenKind::Normal,
            });
        }
    }

    tokens
}

pub fn find_matching_bracket(text: &str, caret: usize) -> Option<(usize, usize)> {
    let bytes = text.as_bytes();
    let check_pos = |pos: usize| -> Option<(usize, u8)> {
        let b = *bytes.get(pos)?;
        if matches!(b, b'(' | b')' | b'[' | b']' | b'{' | b'}') {
            Some((pos, b))
        } else {
            None
        }
    };

    let (pos, b) = caret
        .checked_sub(1)
        .and_then(check_pos)
        .or_else(|| check_pos(caret))?;

    let (open, close, forward) = match b {
        b'(' => (b'(', b')', true),
        b'[' => (b'[', b']', true),
        b'{' => (b'{', b'}', true),
        b')' => (b'(', b')', false),
        b']' => (b'[', b']', false),
        b'}' => (b'{', b'}', false),
        _ => return None,
    };

    let mut depth = 0i32;
    if forward {
        let mut idx = pos;
        while idx < bytes.len() {
            if bytes[idx] == open {
                depth += 1;
            } else if bytes[idx] == close {
                depth -= 1;
                if depth == 0 {
                    return Some((pos, idx));
                }
            }
            idx += 1;
        }
    } else {
        let mut idx = pos as isize;
        while idx >= 0 {
            let u = idx as usize;
            if bytes[u] == close {
                depth += 1;
            } else if bytes[u] == open {
                depth -= 1;
                if depth == 0 {
                    return Some((u, pos));
                }
            }
            idx -= 1;
        }
    }
    None
}

pub fn format_c_cpp_code(code: &str, indent_width: usize) -> String {
    let unit = " ".repeat(indent_width.clamp(1, 8));
    let normalized = code.replace("\r\n", "\n");
    let mut out = Vec::new();
    let mut indent: usize = 0;
    let mut in_block_comment = false;

    for raw in normalized.split('\n') {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            out.push(String::new());
            continue;
        }

        if in_block_comment {
            out.push(format!("{}{}", unit.repeat(indent), trimmed));
            if trimmed.contains("*/") {
                in_block_comment = false;
            }
            continue;
        }

        if trimmed.starts_with('#') {
            out.push(trimmed.to_string());
            continue;
        }

        let leading_close = trimmed.chars().take_while(|&c| c == '}').count();
        indent = indent.saturating_sub(leading_close);

        let is_case_or_access = trimmed.starts_with("case ")
            || trimmed.starts_with("case\t")
            || trimmed.starts_with("default:")
            || trimmed.starts_with("public:")
            || trimmed.starts_with("private:")
            || trimmed.starts_with("protected:");
        let effective_indent = if is_case_or_access {
            indent.saturating_sub(1)
        } else {
            indent
        };
        out.push(format!("{}{}", unit.repeat(effective_indent), trimmed));

        let mut open_braces: isize = 0;
        let mut close_braces: isize = 0;
        let mut in_str = false;
        let mut str_ch = '\0';
        let mut esc = false;
        let chars: Vec<char> = trimmed.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            let ch = chars[i];
            let nxt = chars.get(i + 1).copied().unwrap_or('\0');
            if in_str {
                if esc {
                    esc = false;
                } else if ch == '\\' {
                    esc = true;
                } else if ch == str_ch {
                    in_str = false;
                }
                i += 1;
                continue;
            }
            if ch == '/' && nxt == '/' {
                break;
            }
            if ch == '/' && nxt == '*' {
                in_block_comment = true;
                i += 2;
                continue;
            }
            if ch == '"' || ch == '\'' {
                in_str = true;
                str_ch = ch;
                i += 1;
                continue;
            }
            if ch == '{' {
                open_braces += 1;
            } else if ch == '}' {
                close_braces += 1;
            }
            i += 1;
        }

        let net_after_leading = open_braces - (close_braces - leading_close as isize).max(0);
        indent = (indent as isize + net_after_leading).max(0) as usize;
    }

    // Collapse 3+ consecutive empty lines into 2
    let joined = out.join("\n");
    let mut final_out = String::with_capacity(joined.len());
    let mut newline_run = 0usize;
    for ch in joined.chars() {
        if ch == '\n' {
            newline_run += 1;
            if newline_run <= 2 {
                final_out.push(ch);
            }
        } else {
            newline_run = 0;
            final_out.push(ch);
        }
    }
    final_out
}

pub const C_CPP_HEADERS: &[&str] = &[
    "stdio.h",
    "stdlib.h",
    "string.h",
    "math.h",
    "ctype.h",
    "stdbool.h",
    "stdint.h",
    "time.h",
    "limits.h",
    "errno.h",
    "assert.h",
    "iostream",
    "vector",
    "string",
    "algorithm",
    "numeric",
    "cmath",
    "map",
    "unordered_map",
    "set",
    "unordered_set",
    "queue",
    "stack",
    "deque",
    "utility",
    "iomanip",
    "fstream",
    "sstream",
    "memory",
    "functional",
];

pub const C_CPP_WORDS: &[&str] = &[
    "auto",
    "break",
    "case",
    "char",
    "const",
    "continue",
    "default",
    "do",
    "double",
    "else",
    "enum",
    "extern",
    "float",
    "for",
    "goto",
    "if",
    "inline",
    "int",
    "long",
    "register",
    "restrict",
    "return",
    "short",
    "signed",
    "sizeof",
    "static",
    "struct",
    "switch",
    "typedef",
    "union",
    "unsigned",
    "void",
    "volatile",
    "while",
    "bool",
    "true",
    "false",
    "nullptr",
    "class",
    "namespace",
    "using",
    "public",
    "private",
    "protected",
    "template",
    "typename",
    "virtual",
    "override",
    "new",
    "delete",
    "try",
    "catch",
    "throw",
    "constexpr",
    "noexcept",
    "printf",
    "scanf",
    "fprintf",
    "fscanf",
    "sprintf",
    "sscanf",
    "snprintf",
    "fgets",
    "puts",
    "putchar",
    "getchar",
    "fflush",
    "fopen",
    "fclose",
    "fread",
    "fwrite",
    "malloc",
    "calloc",
    "realloc",
    "free",
    "memcpy",
    "memset",
    "memmove",
    "strlen",
    "strcpy",
    "strncpy",
    "strcat",
    "strcmp",
    "strstr",
    "strchr",
    "atoi",
    "atof",
    "strtol",
    "qsort",
    "bsearch",
    "abs",
    "labs",
    "sqrt",
    "pow",
    "sin",
    "cos",
    "tan",
    "floor",
    "ceil",
    "std::cout",
    "std::cin",
    "std::cerr",
    "std::endl",
    "std::string",
    "std::vector",
    "std::map",
    "std::unordered_map",
    "std::set",
    "std::pair",
    "std::sort",
    "std::reverse",
    "std::min",
    "std::max",
    "std::swap",
    "std::getline",
    "std::accumulate",
    "std::make_pair",
    "std::unique_ptr",
    "push_back",
    "emplace_back",
    "pop_back",
    "size",
    "empty",
    "clear",
    "begin",
    "end",
    "find",
    "insert",
    "erase",
    "#include",
    "#define",
    "#ifndef",
    "#ifdef",
    "#endif",
    "#pragma once",
    "int main()",
    "int main(int argc, char *argv[])",
];

#[derive(Clone, Debug)]
pub struct CompletionCandidate {
    pub display: String,
    pub insert_text: String,
}

pub fn collect_completions(
    full_text: &str,
    line_before_caret: &str,
) -> Option<(usize, Vec<CompletionCandidate>)> {
    // 1. Check `#include <prefix`
    if let Some(lt_idx) = line_before_caret.rfind('<') {
        let before_lt = line_before_caret[..lt_idx].trim();
        if before_lt.starts_with('#') && before_lt.contains("include") {
            let prefix = &line_before_caret[lt_idx + 1..];
            if prefix
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
            {
                let low = prefix.to_ascii_lowercase();
                let mut list: Vec<CompletionCandidate> = C_CPP_HEADERS
                    .iter()
                    .filter(|h| h.to_ascii_lowercase().starts_with(&low))
                    .map(|h| CompletionCandidate {
                        display: (*h).to_string(),
                        insert_text: format!("{h}>"),
                    })
                    .collect();
                list.truncate(20);
                return Some((prefix.len(), list));
            }
        }
    }

    // 2. Identifier / keyword prefix
    let bytes = line_before_caret.as_bytes();
    let mut start = bytes.len();
    while start > 0 {
        let b = bytes[start - 1];
        if b.is_ascii_alphanumeric() || matches!(b, b'_' | b'#' | b':') {
            start -= 1;
        } else {
            break;
        }
    }
    let prefix = &line_before_caret[start..];
    if prefix.is_empty() {
        return None;
    }

    let low_prefix = prefix.to_ascii_lowercase();
    let mut pool: BTreeSet<String> = BTreeSet::new();
    for &w in C_CPP_WORDS {
        pool.insert(w.to_string());
    }

    // Extract identifiers of len >= 3 from buffer
    let mut cur = String::new();
    for ch in full_text.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            cur.push(ch);
        } else {
            if cur.len() >= 3
                && !cur.chars().next().unwrap().is_ascii_digit()
                && cur != prefix
            {
                pool.insert(cur.clone());
            }
            cur.clear();
        }
    }
    if cur.len() >= 3 && !cur.chars().next().unwrap().is_ascii_digit() && cur != prefix {
        pool.insert(cur);
    }

    let mut matches: Vec<String> = pool
        .into_iter()
        .filter(|item| {
            let l = item.to_ascii_lowercase();
            l != low_prefix && (l.starts_with(&low_prefix) || l.contains(&low_prefix))
        })
        .collect();

    matches.sort_by(|a, b| {
        let al = a.to_ascii_lowercase();
        let bl = b.to_ascii_lowercase();
        let a_starts = usize::from(!al.starts_with(&low_prefix));
        let b_starts = usize::from(!bl.starts_with(&low_prefix));
        a_starts.cmp(&b_starts).then_with(|| al.cmp(&bl))
    });
    matches.truncate(18);

    if matches.is_empty() {
        return None;
    }

    let candidates = matches
        .into_iter()
        .map(|m| CompletionCandidate {
            display: m.clone(),
            insert_text: m,
        })
        .collect();

    Some((prefix.len(), candidates))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tokenizer_block_comments_and_keywords() {
        let mut in_comment = false;
        let s1 = tokenize_line("int x = /* start", &mut in_comment);
        assert!(in_comment);
        assert!(s1.iter().any(|t| t.kind == TokenKind::Type));
        assert!(s1.iter().any(|t| t.kind == TokenKind::Comment));

        let s2 = tokenize_line("still comment */ return 42;", &mut in_comment);
        assert!(!in_comment);
        assert!(s2.iter().any(|t| t.kind == TokenKind::Keyword));
        assert!(s2.iter().any(|t| t.kind == TokenKind::Number));
    }

    #[test]
    fn test_matching_brackets() {
        let code = "int main() { return (1 + 2); }";
        let open_brace = code.find('{').unwrap();
        let close_brace = code.rfind('}').unwrap();
        assert_eq!(
            find_matching_bracket(code, open_brace),
            Some((open_brace, close_brace))
        );
        assert_eq!(
            find_matching_bracket(code, close_brace + 1),
            Some((open_brace, close_brace))
        );
    }

    #[test]
    fn test_auto_format_and_completions() {
        let raw = "  #include <stdio.h>\nint main() {\nint a = 1 + 2;\n  return a;\n}\n";
        let formatted = format_c_cpp_code(raw, 4);
        assert!(formatted.contains("#include <stdio.h>\n"));
        assert!(formatted.contains("    int a = 1 + 2;\n"));
        assert!(formatted.contains("    return a;\n"));

        let (_prefix_len, header_items) =
            collect_completions("#include <std", "#include <std").expect("header completions");
        assert!(header_items.iter().any(|c| c.display == "stdio.h"));

        let (_prefix_len2, word_items) =
            collect_completions("int my_special_var = 0;\nmy_sp", "my_sp")
                .expect("identifier completion");
        assert!(word_items.iter().any(|c| c.display == "my_special_var"));
    }
}
