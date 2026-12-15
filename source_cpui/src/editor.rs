use crate::state::{Diagnostic, Settings};
use crate::syntax::{
    CompletionCandidate, SyntaxPalette, TokenSpan, collect_completions, find_matching_bracket,
    format_c_cpp_code, tokenize_line,
};
use cpui::{
    Color, CursorIcon, Font, FontSystem, Frame, Key, Place, Rect, Response, Shortcut,
    TextDirection, Ui,
};
use std::collections::{BTreeSet, HashMap, VecDeque};
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::time::{Duration, Instant};
use unicode_segmentation::UnicodeSegmentation;

pub const EDITOR_AREA_TAG: u32 = 1;

#[derive(Clone, Debug)]
struct UndoStep {
    at: usize,
    removed: String,
    inserted: String,
    before_caret: usize,
    before_anchor: usize,
    after_caret: usize,
    after_anchor: usize,
    join_kind: u8, // 0 = never, 1 = typing, 2 = deleting
}

#[derive(Default, Clone, Debug)]
pub struct TabUndoHistory {
    steps: VecDeque<UndoStep>,
    done: usize,
    last_time: Option<Instant>,
    last_hash: u64,
}

impl TabUndoHistory {
    fn sync(&mut self, text: &str) {
        let h = hash_str(text);
        if !self.steps.is_empty() && h != self.last_hash {
            *self = Self::default();
        }
    }

    pub fn replace(
        &mut self,
        text: &mut String,
        caret: &mut usize,
        anchor: &mut usize,
        range: Range<usize>,
        insert: &str,
        join_kind: u8,
    ) {
        self.sync(text);
        let now = Instant::now();
        let after = range.start + insert.len();
        let removed = text[range.clone()].to_string();
        self.steps.truncate(self.done);

        let can_join = if join_kind != 0
            && let Some(last) = self.steps.back()
        {
            last.join_kind == join_kind
                && last.after_caret == *caret
                && last.after_anchor == *anchor
                && self
                    .last_time
                    .is_some_and(|t| now.saturating_duration_since(t) < Duration::from_secs(1))
        } else {
            false
        };

        if can_join && let Some(step) = self.steps.back_mut() {
            if join_kind == 1 {
                step.inserted.push_str(insert);
            } else if range.end == step.at {
                step.removed.insert_str(0, &removed);
                step.at = range.start;
            } else {
                step.removed.push_str(&removed);
            }
            step.after_caret = after;
            step.after_anchor = after;
        } else {
            if self.steps.len() >= 120 {
                self.steps.pop_front();
            }
            self.steps.push_back(UndoStep {
                at: range.start,
                removed,
                inserted: insert.to_string(),
                before_caret: *caret,
                before_anchor: *anchor,
                after_caret: after,
                after_anchor: after,
                join_kind,
            });
        }

        self.done = self.steps.len();
        text.replace_range(range, insert);
        *caret = after;
        *anchor = after;
        self.last_time = Some(now);
        self.last_hash = hash_str(text);
    }

    pub fn undo(&mut self, text: &mut String, caret: &mut usize, anchor: &mut usize) -> bool {
        self.sync(text);
        let Some(step) = self.done.checked_sub(1).map(|i| &self.steps[i]) else {
            return false;
        };
        text.replace_range(step.at..step.at + step.inserted.len(), &step.removed);
        *caret = step.before_caret.min(text.len());
        *anchor = step.before_anchor.min(text.len());
        self.done -= 1;
        self.last_time = None;
        self.last_hash = hash_str(text);
        true
    }

    pub fn redo(&mut self, text: &mut String, caret: &mut usize, anchor: &mut usize) -> bool {
        self.sync(text);
        let Some(step) = self.steps.get(self.done) else {
            return false;
        };
        text.replace_range(step.at..step.at + step.removed.len(), &step.inserted);
        *caret = step.after_caret.min(text.len());
        *anchor = step.after_anchor.min(text.len());
        self.done += 1;
        self.last_time = None;
        self.last_hash = hash_str(text);
        true
    }
}

fn hash_str(s: &str) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}

#[derive(Clone, Copy, Debug)]
pub struct VisualRow {
    pub line_idx: usize,
    pub start: usize,
    pub end: usize,
    pub is_first_of_line: bool,
}

#[derive(Clone, Default)]
pub struct CachedLines {
    content_hash: u64,
    pub starts: Vec<usize>,
    pub ends: Vec<usize>,
    pub tokens: Vec<Vec<TokenSpan>>,
    pub max_line_chars: usize,
    visual_wrap_cols: usize,
    pub visual_rows: Vec<VisualRow>,
}

impl CachedLines {
    pub fn ensure(&mut self, text: &str) {
        let h = hash_str(text);
        if self.content_hash == h && !self.starts.is_empty() {
            return;
        }
        self.content_hash = h;
        self.starts.clear();
        self.ends.clear();
        self.tokens.clear();
        self.max_line_chars = 0;
        self.visual_wrap_cols = usize::MAX;
        self.visual_rows.clear();

        let mut in_block = false;
        let bytes = text.as_bytes();
        let mut line_start = 0usize;
        let mut i = 0usize;
        while i < bytes.len() {
            if bytes[i] == b'\n' {
                let line_end = if i > line_start && bytes[i - 1] == b'\r' {
                    i - 1
                } else {
                    i
                };
                let slice = &text[line_start..line_end];
                self.max_line_chars = self.max_line_chars.max(slice.chars().count());
                self.starts.push(line_start);
                self.ends.push(line_end);
                self.tokens.push(tokenize_line(slice, &mut in_block));
                line_start = i + 1;
            }
            i += 1;
        }
        let slice = &text[line_start..];
        self.max_line_chars = self.max_line_chars.max(slice.chars().count());
        self.starts.push(line_start);
        self.ends.push(text.len());
        self.tokens.push(tokenize_line(slice, &mut in_block));
    }

    pub fn ensure_visual(&mut self, text: &str, wrap_cols: usize) {
        self.ensure(text);
        if self.visual_wrap_cols == wrap_cols && !self.visual_rows.is_empty() {
            return;
        }
        self.visual_wrap_cols = wrap_cols;
        self.visual_rows.clear();

        for (ln, (&s, &e)) in self.starts.iter().zip(self.ends.iter()).enumerate() {
            if wrap_cols == 0 || s == e {
                self.visual_rows.push(VisualRow {
                    line_idx: ln,
                    start: s,
                    end: e,
                    is_first_of_line: true,
                });
                continue;
            }

            let mut seg_start = s;
            let mut is_first = true;
            while seg_start < e {
                let mut count = 0usize;
                let mut last_break: Option<usize> = None;
                let mut split_at = e;
                for (rel, ch) in text[seg_start..e].char_indices() {
                    if count > 0 && count >= wrap_cols {
                        split_at = last_break.unwrap_or(seg_start + rel);
                        break;
                    }
                    count += 1;
                    if ch.is_whitespace() || matches!(ch, ',' | ';' | ')' | ']' | '}' | '.') {
                        last_break = Some(seg_start + rel + ch.len_utf8());
                    }
                }
                if split_at <= seg_start {
                    split_at = seg_start
                        + text[seg_start..e]
                            .chars()
                            .next()
                            .map_or(1, char::len_utf8);
                }
                self.visual_rows.push(VisualRow {
                    line_idx: ln,
                    start: seg_start,
                    end: split_at,
                    is_first_of_line: is_first,
                });
                is_first = false;
                seg_start = split_at;
            }
        }
        if self.visual_rows.is_empty() {
            self.visual_rows.push(VisualRow {
                line_idx: 0,
                start: 0,
                end: 0,
                is_first_of_line: true,
            });
        }
    }

    pub fn line_count(&self) -> usize {
        self.starts.len().max(1)
    }

    pub fn visual_row_count(&self) -> usize {
        self.visual_rows.len().max(1)
    }

    pub fn line_of_offset(&self, pos: usize) -> usize {
        self.starts
            .partition_point(|&s| s <= pos)
            .saturating_sub(1)
            .min(self.starts.len().saturating_sub(1))
    }

    pub fn visual_row_of_offset(&self, pos: usize) -> usize {
        if self.visual_rows.is_empty() {
            return self.line_of_offset(pos);
        }
        self.visual_rows
            .partition_point(|r| r.start <= pos)
            .saturating_sub(1)
            .min(self.visual_rows.len().saturating_sub(1))
    }

    pub fn first_visual_row_of_line(&self, line_idx: usize) -> usize {
        if self.visual_rows.is_empty() {
            return line_idx;
        }
        self.visual_rows
            .partition_point(|r| r.line_idx < line_idx)
            .min(self.visual_rows.len().saturating_sub(1))
    }
}

#[derive(Clone, Debug)]
pub struct AutocompletePopup {
    pub open: bool,
    pub prefix_len: usize,
    pub items: Vec<CompletionCandidate>,
    pub selected: usize,
}

impl Default for AutocompletePopup {
    fn default() -> Self {
        Self {
            open: false,
            prefix_len: 0,
            items: Vec::new(),
            selected: 0,
        }
    }
}

pub struct EditorViewState {
    pub caret: usize,
    pub anchor: usize,
    pub scroll_x: f32,
    pub scroll_y: f32,
    pub preferred_x: Option<f32>,
    pub tab_states: HashMap<String, (usize, usize, f32, f32)>,
    pub undo_map: HashMap<String, TabUndoHistory>,
    pub cached: CachedLines,
    pub drag_selecting: bool,
    pub drag_vbar: Option<(f32, f32)>,
    pub drag_hbar: Option<(f32, f32)>,
    pub last_click: Option<(Instant, (f32, f32))>,
    pub click_streak: u8,
    pub wrap_cols: usize,
    pub last_rect: Rect,
    pub focused: bool,
    pub focus_requested: bool,
    pub preedit: String,
    pub preedit_cursor: Option<(usize, usize)>,
    pub revision: u64,
    pub autocomplete: AutocompletePopup,
    pub pending_scroll_to_line: Option<usize>,
    pub copy_requested: bool,
    pub cut_requested: bool,
    pub select_all_requested: bool,
    pub toggle_comment_requested: bool,
    pub format_requested: bool,
}

impl Default for EditorViewState {
    fn default() -> Self {
        Self {
            caret: 0,
            anchor: 0,
            scroll_x: 0.0,
            scroll_y: 0.0,
            preferred_x: None,
            tab_states: HashMap::new(),
            undo_map: HashMap::new(),
            cached: CachedLines::default(),
            drag_selecting: false,
            drag_vbar: None,
            drag_hbar: None,
            last_click: None,
            click_streak: 0,
            wrap_cols: 0,
            last_rect: Rect::default(),
            focused: false,
            focus_requested: true,
            preedit: String::new(),
            preedit_cursor: None,
            revision: 1,
            autocomplete: AutocompletePopup::default(),
            pending_scroll_to_line: None,
            copy_requested: false,
            cut_requested: false,
            select_all_requested: false,
            toggle_comment_requested: false,
            format_requested: false,
        }
    }
}

impl EditorViewState {
    pub fn bump(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn selection_range(&self) -> Range<usize> {
        self.caret.min(self.anchor)..self.caret.max(self.anchor)
    }

    pub fn has_selection(&self) -> bool {
        self.caret != self.anchor
    }

    pub fn clamp_to(&mut self, text: &str) {
        self.caret = clamp_boundary(text, self.caret);
        self.anchor = clamp_boundary(text, self.anchor);
    }

    pub fn save_tab_cursor(&mut self, tab_id: &str) {
        self.tab_states.insert(
            tab_id.to_string(),
            (self.caret, self.anchor, self.scroll_x, self.scroll_y),
        );
    }

    pub fn restore_tab_cursor(&mut self, tab_id: &str, text: &str) {
        if let Some(&(c, a, sx, sy)) = self.tab_states.get(tab_id) {
            self.caret = clamp_boundary(text, c);
            self.anchor = clamp_boundary(text, a);
            self.scroll_x = sx;
            self.scroll_y = sy;
        } else {
            self.caret = 0;
            self.anchor = 0;
            self.scroll_x = 0.0;
            self.scroll_y = 0.0;
        }
        self.preferred_x = None;
        self.autocomplete.open = false;
        self.cached.ensure(text);
        self.bump();
    }

    pub fn line_col_1based(&mut self, text: &str) -> (usize, usize) {
        self.cached.ensure(text);
        self.clamp_to(text);
        let ln = self.cached.line_of_offset(self.caret);
        let start = self.cached.starts[ln];
        let col = text[start..self.caret].chars().count() + 1;
        (ln + 1, col)
    }

    pub fn gutter_width(&self, fonts: &FontSystem, font_size: f32) -> f32 {
        let lines = self.cached.line_count();
        let digits = format!("{lines}").len().max(2);
        let sample = "8".repeat(digits);
        let num_w = fonts.measure(Font::mono((font_size * 0.88).max(10.0)), &sample);
        14.0 + (num_w + 14.0).max(30.0) + 14.0
    }

    pub fn gutter_width_frame(&self, frame: &mut Frame<'_>, font_size: f32) -> f32 {
        let lines = self.cached.line_count();
        let digits = format!("{lines}").len().max(2);
        let sample = "8".repeat(digits);
        let num_w = frame.measure(Font::mono((font_size * 0.88).max(10.0)), &sample);
        14.0 + (num_w + 14.0).max(30.0) + 14.0
    }

    pub fn line_height(font_size: f32) -> f32 {
        (font_size * 1.55).round().max(18.0)
    }
}

fn clamp_boundary(text: &str, mut pos: usize) -> usize {
    pos = pos.min(text.len());
    while !text.is_char_boundary(pos) {
        pos -= 1;
    }
    pos
}

fn prev_grapheme(text: &str, pos: usize) -> usize {
    if pos == 0 {
        return 0;
    }
    let slice = &text[..pos];
    slice
        .grapheme_indices(true)
        .next_back()
        .map(|(i, _)| i)
        .unwrap_or(0)
}

fn next_grapheme(text: &str, pos: usize) -> usize {
    if pos >= text.len() {
        return text.len();
    }
    let slice = &text[pos..];
    slice
        .graphemes(true)
        .next()
        .map(|g| pos + g.len())
        .unwrap_or(text.len())
}

fn prev_word(text: &str, pos: usize) -> usize {
    if pos == 0 {
        return 0;
    }
    let mut p = prev_grapheme(text, pos);
    while p > 0 {
        let ch = text[p..].chars().next().unwrap_or(' ');
        if !ch.is_whitespace() {
            break;
        }
        p = prev_grapheme(text, p);
    }
    let is_word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let first_word = text[p..].chars().next().is_some_and(is_word);
    while p > 0 {
        let prev = prev_grapheme(text, p);
        let ch = text[prev..].chars().next().unwrap_or(' ');
        if is_word(ch) != first_word || ch.is_whitespace() {
            break;
        }
        p = prev;
    }
    p
}

fn next_word(text: &str, pos: usize) -> usize {
    if pos >= text.len() {
        return text.len();
    }
    let is_word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let mut p = pos;
    let first = text[p..].chars().next().unwrap_or(' ');
    if first.is_whitespace() {
        while p < text.len() && text[p..].chars().next().is_some_and(char::is_whitespace) {
            p = next_grapheme(text, p);
        }
        return p;
    }
    let start_word = is_word(first);
    while p < text.len() {
        let ch = text[p..].chars().next().unwrap_or(' ');
        if ch.is_whitespace() || is_word(ch) != start_word {
            break;
        }
        p = next_grapheme(text, p);
    }
    while p < text.len() && text[p..].chars().next().is_some_and(char::is_whitespace) {
        p = next_grapheme(text, p);
    }
    p
}

pub struct EditorOutcome {
    pub content_changed: bool,
    pub cursor_moved: bool,
    pub toggled_breakpoint_line: Option<u32>,
    pub font_size_delta: f32,
    pub open_context_menu: bool,
}

#[allow(clippy::too_many_arguments)]
pub fn show_editor_widget(
    ui: &mut Ui<'_>,
    editor: &mut EditorViewState,
    tab_id: &str,
    tab_name: &str,
    text: &mut String,
    settings: &Settings,
    diagnostics: &[Diagnostic],
    _breakpoints: &BTreeSet<u32>,
    _debug_line: Option<(&str, usize)>,
    _find_query: &str,
) -> (Response, EditorOutcome) {
    let mut outcome = EditorOutcome {
        content_changed: false,
        cursor_moved: false,
        toggled_breakpoint_line: None,
        font_size_delta: 0.0,
        open_context_menu: false,
    };

    editor.cached.ensure_visual(text, editor.wrap_cols);
    editor.clamp_to(text);

    // Handle autocomplete keys BEFORE custom_area claims them if popup is open
    let ac_no_mods = !ui.input().command && !ui.input().shortcuts.iter().any(|s| s.mods.alt || s.mods.ctrl);
    if editor.autocomplete.open && editor.focused && ac_no_mods {
        if ui.take_key(Key::Escape) {
            editor.autocomplete.open = false;
            editor.bump();
        } else if ui.take_key(Key::Down) {
            if !editor.autocomplete.items.is_empty() {
                editor.autocomplete.selected =
                    (editor.autocomplete.selected + 1) % editor.autocomplete.items.len();
                editor.bump();
            }
        } else if ui.take_key(Key::Up) {
            if !editor.autocomplete.items.is_empty() {
                editor.autocomplete.selected = editor
                    .autocomplete
                    .selected
                    .checked_sub(1)
                    .unwrap_or(editor.autocomplete.items.len() - 1);
                editor.bump();
            }
        } else if ui.take_key(Key::Enter) || ui.take_key(Key::Tab) {
            if let Some(cand) = editor
                .autocomplete
                .items
                .get(editor.autocomplete.selected)
                .cloned()
            {
                let start = editor.caret.saturating_sub(editor.autocomplete.prefix_len);
                let end = editor.caret;
                let history = editor.undo_map.entry(tab_id.to_string()).or_default();
                history.replace(
                    text,
                    &mut editor.caret,
                    &mut editor.anchor,
                    start..end,
                    &cand.insert_text,
                    0,
                );
                editor.cached.ensure(text);
                outcome.content_changed = true;
                outcome.cursor_moved = true;
            }
            editor.autocomplete.open = false;
            editor.bump();
        }
    }

    let resp = ui
        .custom_area(EDITOR_AREA_TAG, cpui::Sizing::FILL, cpui::Sizing::FILL)
        .opaque()
        .ime()
        .revision(editor.revision)
        .response();

    if std::mem::take(&mut editor.focus_requested) {
        ui.focus(&resp);
    }

    if resp.focused() != editor.focused {
        editor.focused = resp.focused();
        editor.bump();
    }

    let rect = resp.rect();
    editor.last_rect = rect;

    let fonts = ui.font_system().clone();
    let font_size = settings.font_size.clamp(11.0, 26.0);
    let font = Font::mono(font_size);
    let line_h = EditorViewState::line_height(font_size);
    let gutter_w = editor.gutter_width(&fonts, font_size);
    let code_x = rect.x + gutter_w + 8.0;
    let code_w = (rect.w - gutter_w - 16.0).max(40.0);
    let approx_char_w = fonts.metrics(font).cell.max(font_size * 0.6);
    let wrap_cols = if settings.word_wrap {
        ((code_w - 14.0) / approx_char_w).floor().max(12.0) as usize
    } else {
        0
    };
    editor.wrap_cols = wrap_cols;
    editor.cached.ensure_visual(text, wrap_cols);
    if settings.word_wrap {
        editor.scroll_x = 0.0;
    }

    let total_lines = editor.cached.line_count();
    let total_rows = editor.cached.visual_row_count();
    let content_h = total_rows as f32 * line_h + 24.0;
    let max_scroll_y = (content_h - rect.h).max(0.0);
    let content_w = (editor.cached.max_line_chars as f32 + 6.0) * approx_char_w;
    let max_scroll_x = if settings.word_wrap {
        0.0
    } else {
        (content_w - code_w).max(0.0)
    };
    editor.scroll_y = editor.scroll_y.clamp(0.0, max_scroll_y);
    editor.scroll_x = editor.scroll_x.clamp(0.0, max_scroll_x);

    // Pending scroll to line (from error click, find match, or debugger)
    if let Some(target_line) = editor.pending_scroll_to_line.take() {
        let ln = target_line.min(total_lines.saturating_sub(1));
        let vrow = editor.cached.first_visual_row_of_line(ln);
        let target_y = vrow as f32 * line_h;
        if target_y < editor.scroll_y || target_y + line_h > editor.scroll_y + rect.h {
            editor.scroll_y = (target_y - rect.h * 0.35).clamp(0.0, max_scroll_y);
        }
        editor.bump();
    }

    // Ctrl + Mouse Wheel zoom
    if let Some(pinch) = ui.pinch_on(&resp) {
        if (pinch.factor - 1.0).abs() > 0.001 {
            outcome.font_size_delta = if pinch.factor > 1.0 { 1.0 } else { -1.0 };
        }
    }

    // Scroll wheel
    let hovered = resp.hovered();
    if hovered {
        let sy = ui.input().scroll;
        let sx = ui.input().scroll_x;
        if sy.abs() > 0.01 || sx.abs() > 0.01 {
            if ui.input().shift && sx.abs() < 0.01 && !settings.word_wrap {
                editor.scroll_x = (editor.scroll_x + sy).clamp(0.0, max_scroll_x);
            } else {
                editor.scroll_y = (editor.scroll_y + sy).clamp(0.0, max_scroll_y);
                editor.scroll_x = (editor.scroll_x + sx).clamp(0.0, max_scroll_x);
            }
            editor.bump();
        }
    }

    let over_vbar = max_scroll_y > 0.0
        && rect.h > 20.0
        && ui
            .pointer()
            .is_some_and(|(px, _)| px >= rect.right() - 12.0 && px <= rect.right());
    let over_hbar = max_scroll_x > 0.0
        && code_w > 24.0
        && ui
            .pointer()
            .is_some_and(|(px, py)| py >= rect.bottom() - 12.0 && py <= rect.bottom() && px >= rect.x + gutter_w);

    // Cursor icon & Gutter hover tooltip
    if let Some((px, py)) = ui.pointer()
        && hovered
    {
        if over_vbar || over_hbar || editor.drag_vbar.is_some() || editor.drag_hbar.is_some() {
            ui.set_cursor(CursorIcon::Default);
        } else if px < rect.x + gutter_w {
            ui.set_cursor(CursorIcon::Pointer);
            // Check if hovering diagnostic gutter
            if px >= rect.x + gutter_w - 16.0 && settings.highlight_errors {
                let vrow_idx = ((py - rect.y + editor.scroll_y) / line_h)
                    .floor()
                    .max(0.0) as usize;
                let vrow = editor.cached.visual_rows
                    [vrow_idx.min(total_rows.saturating_sub(1))];
                let ln_1 = vrow.line_idx + 1;
                let tab_low = tab_name.to_ascii_lowercase();
                if let Some(d) = diagnostics
                    .iter()
                    .find(|d| d.file.to_ascii_lowercase() == tab_low && d.line == ln_1)
                {
                    let kind = if d.is_warning { "WARNING" } else { "ERROR" };
                    ui.tooltip(
                        &resp,
                        format!("{kind} (Ln {}, Col {}): {}", d.line, d.col, d.message),
                    );
                }
            }
        } else {
            ui.set_cursor(CursorIcon::Text);
        }
    }

    // Right click for context menu
    if resp.secondary_clicked() {
        outcome.open_context_menu = true;
    }

    // Mouse press / draggable scrollbars / multi-click word+line / drag selection / gutter breakpoint toggle
    if resp.pressed()
        && ui.input().pressed
        && let Some((px, py)) = ui.pointer()
    {
        if over_vbar {
            let thumb_h = ((rect.h / content_h) * rect.h).max(24.0).min(rect.h);
            let thumb_y = rect.y + (editor.scroll_y / max_scroll_y) * (rect.h - thumb_h);
            if py < thumb_y || py > thumb_y + thumb_h {
                let ratio = ((py - rect.y - thumb_h * 0.5) / (rect.h - thumb_h).max(1.0))
                    .clamp(0.0, 1.0);
                editor.scroll_y = ratio * max_scroll_y;
                editor.bump();
            }
            editor.drag_vbar = Some((py, editor.scroll_y));
        } else if over_hbar {
            let thumb_w = ((code_w / content_w) * code_w).max(24.0).min(code_w);
            let thumb_x = (rect.x + gutter_w) + (editor.scroll_x / max_scroll_x) * (code_w - thumb_w);
            if px < thumb_x || px > thumb_x + thumb_w {
                let ratio = ((px - (rect.x + gutter_w) - thumb_w * 0.5)
                    / (code_w - thumb_w).max(1.0))
                .clamp(0.0, 1.0);
                editor.scroll_x = ratio * max_scroll_x;
                editor.bump();
            }
            editor.drag_hbar = Some((px, editor.scroll_x));
        } else {
            let rel_y = (py - rect.y + editor.scroll_y).max(0.0);
            let vrow_idx = ((rel_y / line_h).floor() as usize).min(total_rows.saturating_sub(1));
            let vrow = editor.cached.visual_rows[vrow_idx];
            let ln = vrow.line_idx;

            if px < rect.x + gutter_w - 14.0 {
                outcome.toggled_breakpoint_line = Some((ln + 1) as u32);
            } else {
                let now = Instant::now();
                let is_multi = editor.last_click.is_some_and(|(t, (lx, ly))| {
                    now.saturating_duration_since(t) <= Duration::from_millis(450)
                        && (px - lx).abs() <= 6.0
                        && (py - ly).abs() <= 6.0
                });
                editor.click_streak = if is_multi {
                    (editor.click_streak + 1).min(3)
                } else {
                    1
                };
                editor.last_click = Some((now, (px, py)));

                let row_str = &text[vrow.start..vrow.end];
                let local_x = (px - code_x + editor.scroll_x).max(0.0);
                let idx_in_row = fonts.index_at(font, row_str, TextDirection::Ltr, local_x);
                let byte_pos = vrow.start + idx_in_row;

                if editor.click_streak == 2 {
                    let s = prev_word_boundary_same(text, byte_pos);
                    let e = next_word_boundary_same(text, byte_pos);
                    editor.anchor = s;
                    editor.caret = e;
                    editor.drag_selecting = false;
                } else if editor.click_streak >= 3 {
                    editor.anchor = editor.cached.starts[ln];
                    editor.caret = editor.cached.ends[ln];
                    editor.drag_selecting = false;
                } else {
                    editor.caret = byte_pos;
                    if !ui.input().shift {
                        editor.anchor = byte_pos;
                    }
                    editor.drag_selecting = true;
                }
                editor.preferred_x = None;
                editor.autocomplete.open = false;
                outcome.cursor_moved = true;
                editor.bump();
            }
        }
    }

    if let Some((start_y, start_scroll)) = editor.drag_vbar {
        if ui.input().down {
            if let Some((_, py)) = ui.pointer() {
                let thumb_h = ((rect.h / content_h) * rect.h).max(24.0).min(rect.h);
                let denom = (rect.h - thumb_h).max(1.0);
                let new_sy = (start_scroll + (py - start_y) * max_scroll_y / denom)
                    .clamp(0.0, max_scroll_y);
                if (new_sy - editor.scroll_y).abs() > 0.2 {
                    editor.scroll_y = new_sy;
                    editor.bump();
                }
            }
        } else {
            editor.drag_vbar = None;
            editor.bump();
        }
    }

    if let Some((start_x, start_scroll)) = editor.drag_hbar {
        if ui.input().down {
            if let Some((px, _)) = ui.pointer() {
                let thumb_w = ((code_w / content_w) * code_w).max(24.0).min(code_w);
                let denom = (code_w - thumb_w).max(1.0);
                let new_sx = (start_scroll + (px - start_x) * max_scroll_x / denom)
                    .clamp(0.0, max_scroll_x);
                if (new_sx - editor.scroll_x).abs() > 0.2 {
                    editor.scroll_x = new_sx;
                    editor.bump();
                }
            }
        } else {
            editor.drag_hbar = None;
            editor.bump();
        }
    }

    if editor.drag_selecting {
        if ui.input().down {
            if let Some((px, py)) = ui.pointer() {
                let rel_y = (py - rect.y + editor.scroll_y).max(0.0);
                let vrow_idx =
                    ((rel_y / line_h).floor() as usize).min(total_rows.saturating_sub(1));
                let vrow = editor.cached.visual_rows[vrow_idx];
                let row_str = &text[vrow.start..vrow.end];
                let local_x = (px - code_x + editor.scroll_x).max(0.0);
                let idx_in_row = fonts.index_at(font, row_str, TextDirection::Ltr, local_x);
                let byte_pos = vrow.start + idx_in_row;
                if byte_pos != editor.caret {
                    editor.caret = byte_pos;
                    outcome.cursor_moved = true;
                    editor.bump();
                }
            }
        } else {
            editor.drag_selecting = false;
        }
    }

    // Keyboard & IME input while focused
    if editor.focused {
        let shortcuts_snapshot = ui.input().shortcuts.clone();
        let has_shortcut = |s: Shortcut| shortcuts_snapshot.contains(&s);
        let any_alt = shortcuts_snapshot.iter().any(|s| s.mods.alt);
        let any_ctrl = ui.input().command || shortcuts_snapshot.iter().any(|s| s.mods.ctrl);

        // Code shortcuts (check raw shortcuts directly since KeySet::EDITING claims Up/Down/Enter/etc.)
        if has_shortcut(Shortcut::new(Key::Space).ctrl())
            || has_shortcut(Shortcut::command(Key::Space))
        {
            ui.take_key(Key::Space);
            trigger_autocomplete(editor, text);
            editor.bump();
        }
        if has_shortcut(Shortcut::command('/'))
            || has_shortcut(Shortcut::command('/').shift())
            || editor.toggle_comment_requested
        {
            editor.toggle_comment_requested = false;
            toggle_line_comments(editor, tab_id, text);
            editor.cached.ensure(text);
            outcome.content_changed = true;
            outcome.cursor_moved = true;
            editor.bump();
        }
        if has_shortcut(Shortcut::new('f').shift().alt()) || editor.format_requested {
            editor.format_requested = false;
            let formatted = format_c_cpp_code(text, settings.tab_size);
            if formatted != *text {
                let history = editor.undo_map.entry(tab_id.to_string()).or_default();
                let len = text.len();
                history.replace(
                    text,
                    &mut editor.caret,
                    &mut editor.anchor,
                    0..len,
                    &formatted,
                    0,
                );
                editor.caret = editor.caret.min(text.len());
                editor.anchor = editor.caret;
                editor.cached.ensure(text);
                outcome.content_changed = true;
                outcome.cursor_moved = true;
                editor.bump();
            }
        }
        if has_shortcut(Shortcut::new(Key::Up).alt()) {
            ui.take_key(Key::Up);
            move_lines(editor, tab_id, text, -1);
            editor.cached.ensure(text);
            outcome.content_changed = true;
            outcome.cursor_moved = true;
            editor.bump();
        } else if has_shortcut(Shortcut::new(Key::Up).shift().alt()) {
            ui.take_key(Key::Up);
            duplicate_lines(editor, tab_id, text, -1);
            editor.cached.ensure(text);
            outcome.content_changed = true;
            outcome.cursor_moved = true;
            editor.bump();
        }
        if has_shortcut(Shortcut::new(Key::Down).alt()) {
            ui.take_key(Key::Down);
            move_lines(editor, tab_id, text, 1);
            editor.cached.ensure(text);
            outcome.content_changed = true;
            outcome.cursor_moved = true;
            editor.bump();
        } else if has_shortcut(Shortcut::new(Key::Down).shift().alt()) {
            ui.take_key(Key::Down);
            duplicate_lines(editor, tab_id, text, 1);
            editor.cached.ensure(text);
            outcome.content_changed = true;
            outcome.cursor_moved = true;
            editor.bump();
        }
        if has_shortcut(Shortcut::command('k').shift()) {
            delete_lines(editor, tab_id, text);
            editor.cached.ensure_visual(text, editor.wrap_cols);
            outcome.content_changed = true;
            outcome.cursor_moved = true;
            editor.bump();
        }
        if has_shortcut(Shortcut::command('d')) {
            if !editor.has_selection() {
                let s = prev_word_boundary_same(text, editor.caret);
                let e = next_word_boundary_same(text, editor.caret);
                editor.anchor = s;
                editor.caret = e;
            } else {
                let sel = editor.selection_range();
                let needle = &text[sel.clone()];
                if !needle.is_empty() {
                    let next_pos = text[sel.end..]
                        .find(needle)
                        .map(|off| sel.end + off)
                        .or_else(|| text[..sel.start].find(needle));
                    if let Some(pos) = next_pos {
                        editor.anchor = pos;
                        editor.caret = pos + needle.len();
                    }
                }
            }
            editor.preferred_x = None;
            outcome.cursor_moved = true;
            editor.bump();
        }

        // Tab / Shift+Tab indent (consume Tab so focus does not jump out of the editor)
        if !any_ctrl && !any_alt && ui.take_key(Key::Tab) {
            let shift = ui.input().shift;
            indent_or_unindent(editor, tab_id, text, settings.tab_size, shift);
            editor.cached.ensure(text);
            outcome.content_changed = true;
            outcome.cursor_moved = true;
            editor.bump();
        }

        // Navigation & editing keys claimed by CustomArea::ime
        let shift = ui.input().shift;
        if ui.key_pressed_on(&resp, Key::SelectAll) || editor.select_all_requested {
            editor.select_all_requested = false;
            editor.anchor = 0;
            editor.caret = text.len();
            editor.preferred_x = None;
            outcome.cursor_moved = true;
            editor.bump();
        }
        if ui.key_pressed_on(&resp, Key::Copy) || editor.copy_requested {
            editor.copy_requested = false;
            if editor.has_selection() {
                ui.copy_text(&text[editor.selection_range()]);
            } else {
                let ln = editor.cached.line_of_offset(editor.caret);
                let line = &text[editor.cached.starts[ln]..editor.cached.ends[ln]];
                ui.copy_text(format!("{line}\n"));
            }
        }
        if ui.key_pressed_on(&resp, Key::Cut) || editor.cut_requested {
            editor.cut_requested = false;
            if editor.has_selection() {
                let range = editor.selection_range();
                ui.copy_text(&text[range.clone()]);
                let history = editor.undo_map.entry(tab_id.to_string()).or_default();
                history.replace(text, &mut editor.caret, &mut editor.anchor, range, "", 0);
                editor.cached.ensure(text);
                outcome.content_changed = true;
                outcome.cursor_moved = true;
                editor.bump();
            }
        }
        if ui.key_pressed_on(&resp, Key::Undo) {
            let history = editor.undo_map.entry(tab_id.to_string()).or_default();
            if history.undo(text, &mut editor.caret, &mut editor.anchor) {
                editor.cached.ensure(text);
                editor.preferred_x = None;
                outcome.content_changed = true;
                outcome.cursor_moved = true;
                editor.bump();
            }
        }
        if ui.key_pressed_on(&resp, Key::Redo) {
            let history = editor.undo_map.entry(tab_id.to_string()).or_default();
            if history.redo(text, &mut editor.caret, &mut editor.anchor) {
                editor.cached.ensure(text);
                editor.preferred_x = None;
                outcome.content_changed = true;
                outcome.cursor_moved = true;
                editor.bump();
            }
        }

        if ui.key_pressed_on(&resp, Key::Left) {
            if !shift && editor.has_selection() {
                let s = editor.selection_range().start;
                editor.caret = s;
                editor.anchor = s;
            } else {
                editor.caret = prev_grapheme(text, editor.caret);
                if !shift {
                    editor.anchor = editor.caret;
                }
            }
            editor.preferred_x = None;
            editor.autocomplete.open = false;
            outcome.cursor_moved = true;
            editor.bump();
        }
        if ui.key_pressed_on(&resp, Key::Right) {
            if !shift && editor.has_selection() {
                let e = editor.selection_range().end;
                editor.caret = e;
                editor.anchor = e;
            } else {
                editor.caret = next_grapheme(text, editor.caret);
                if !shift {
                    editor.anchor = editor.caret;
                }
            }
            editor.preferred_x = None;
            editor.autocomplete.open = false;
            outcome.cursor_moved = true;
            editor.bump();
        }
        if ui.key_pressed_on(&resp, Key::WordLeft) {
            editor.caret = prev_word(text, editor.caret);
            if !shift {
                editor.anchor = editor.caret;
            }
            editor.preferred_x = None;
            editor.autocomplete.open = false;
            outcome.cursor_moved = true;
            editor.bump();
        }
        if ui.key_pressed_on(&resp, Key::WordRight) {
            editor.caret = next_word(text, editor.caret);
            if !shift {
                editor.anchor = editor.caret;
            }
            editor.preferred_x = None;
            editor.autocomplete.open = false;
            outcome.cursor_moved = true;
            editor.bump();
        }
        if !any_ctrl && !any_alt && ui.key_pressed_on(&resp, Key::Up) {
            move_vertical(editor, text, &fonts, font, -1, shift);
            editor.autocomplete.open = false;
            outcome.cursor_moved = true;
            editor.bump();
        }
        if !any_ctrl && !any_alt && ui.key_pressed_on(&resp, Key::Down) {
            move_vertical(editor, text, &fonts, font, 1, shift);
            editor.autocomplete.open = false;
            outcome.cursor_moved = true;
            editor.bump();
        }
        if ui.key_pressed(Key::PageUp) || ui.key_pressed_on(&resp, Key::PageUp) {
            let step = ((rect.h / line_h).floor() as isize).max(1);
            move_vertical(editor, text, &fonts, font, -step, shift);
            outcome.cursor_moved = true;
            editor.bump();
        }
        if ui.key_pressed(Key::PageDown) || ui.key_pressed_on(&resp, Key::PageDown) {
            let step = ((rect.h / line_h).floor() as isize).max(1);
            move_vertical(editor, text, &fonts, font, step, shift);
            outcome.cursor_moved = true;
            editor.bump();
        }
        if ui.key_pressed_on(&resp, Key::Home) {
            if ui.input().command {
                editor.caret = 0;
            } else {
                let ln = editor.cached.line_of_offset(editor.caret);
                let start = editor.cached.starts[ln];
                let end = editor.cached.ends[ln];
                let first_non_ws = text[start..end]
                    .bytes()
                    .position(|b| b != b' ' && b != b'\t')
                    .map(|off| start + off)
                    .unwrap_or(start);
                editor.caret = if editor.caret == first_non_ws {
                    start
                } else {
                    first_non_ws
                };
            }
            if !shift {
                editor.anchor = editor.caret;
            }
            editor.preferred_x = None;
            outcome.cursor_moved = true;
            editor.bump();
        }
        if ui.key_pressed_on(&resp, Key::End) {
            if ui.input().command {
                editor.caret = text.len();
            } else {
                let ln = editor.cached.line_of_offset(editor.caret);
                editor.caret = editor.cached.ends[ln];
            }
            if !shift {
                editor.anchor = editor.caret;
            }
            editor.preferred_x = None;
            outcome.cursor_moved = true;
            editor.bump();
        }

        if ui.key_pressed_on(&resp, Key::Backspace) {
            let range = if editor.has_selection() {
                editor.selection_range()
            } else if editor.caret > 0 {
                if ui.input().command {
                    prev_word(text, editor.caret)..editor.caret
                } else {
                    // Auto-delete empty bracket/quote pair
                    let prev = prev_grapheme(text, editor.caret);
                    let next = next_grapheme(text, editor.caret);
                    let pair = if editor.caret < text.len() {
                        let a = &text[prev..editor.caret];
                        let b = &text[editor.caret..next];
                        matches!(
                            (a, b),
                            ("(", ")") | ("[", "]") | ("{", "}") | ("\"", "\"") | ("'", "'")
                        )
                    } else {
                        false
                    };
                    if pair {
                        prev..next
                    } else {
                        prev..editor.caret
                    }
                }
            } else {
                0..0
            };
            if !range.is_empty() {
                let history = editor.undo_map.entry(tab_id.to_string()).or_default();
                history.replace(text, &mut editor.caret, &mut editor.anchor, range, "", 2);
                editor.cached.ensure(text);
                editor.preferred_x = None;
                editor.autocomplete.open = false;
                outcome.content_changed = true;
                outcome.cursor_moved = true;
                editor.bump();
            }
        }
        if ui.key_pressed_on(&resp, Key::Delete) {
            let range = if editor.has_selection() {
                editor.selection_range()
            } else if editor.caret < text.len() {
                if ui.input().command {
                    editor.caret..next_word(text, editor.caret)
                } else {
                    editor.caret..next_grapheme(text, editor.caret)
                }
            } else {
                0..0
            };
            if !range.is_empty() {
                let history = editor.undo_map.entry(tab_id.to_string()).or_default();
                history.replace(text, &mut editor.caret, &mut editor.anchor, range, "", 2);
                editor.cached.ensure(text);
                editor.preferred_x = None;
                editor.autocomplete.open = false;
                outcome.content_changed = true;
                outcome.cursor_moved = true;
                editor.bump();
            }
        }

        if !any_ctrl && !any_alt && ui.key_pressed_on(&resp, Key::Enter) {
            let range = editor.selection_range();
            let ln = editor.cached.line_of_offset(range.start);
            let line_start = editor.cached.starts[ln];
            let line_slice = &text[line_start..range.start];
            let indent: String = line_slice
                .chars()
                .take_while(|c| *c == ' ' || *c == '\t')
                .collect();
            let prev_ch = text[..range.start].chars().next_back();
            let next_ch = text[range.end..].chars().next();
            let unit = " ".repeat(settings.tab_size.clamp(1, 8));

            let (insert, caret_offset_in_insert) =
                if prev_ch == Some('{') && next_ch == Some('}') {
                    let ins = format!("\n{indent}{unit}\n{indent}");
                    let pos = 1 + indent.len() + unit.len();
                    (ins, pos)
                } else if prev_ch == Some('{') {
                    let ins = format!("\n{indent}{unit}");
                    let pos = ins.len();
                    (ins, pos)
                } else {
                    let ins = format!("\n{indent}");
                    let pos = ins.len();
                    (ins, pos)
                };

            let start_pos = range.start;
            let history = editor.undo_map.entry(tab_id.to_string()).or_default();
            history.replace(
                text,
                &mut editor.caret,
                &mut editor.anchor,
                range,
                &insert,
                0,
            );
            editor.caret = start_pos + caret_offset_in_insert;
            editor.anchor = editor.caret;
            editor.cached.ensure(text);
            editor.preferred_x = None;
            editor.autocomplete.open = false;
            outcome.content_changed = true;
            outcome.cursor_moved = true;
            editor.bump();
        }

        // Typed / pasted / IME committed text
        if let Some(ime) = ui.ime_on(&resp) {
            let typed = ime.text().to_string();
            let pasted = ime.pasted();
            let preedit = ime.preedit().to_string();
            let preedit_cursor = ime.preedit_cursor().map(|r| (r.start, r.end));

            if preedit != editor.preedit || preedit_cursor != editor.preedit_cursor {
                editor.preedit = preedit;
                editor.preedit_cursor = preedit_cursor;
                editor.bump();
            }

            if !typed.is_empty() {
                let normalized = typed.replace("\r\n", "\n").replace('\r', "\n");
                let range = editor.selection_range();
                if !pasted && normalized.chars().count() == 1 {
                    let ch = normalized.chars().next().unwrap();
                    let next_ch = text[range.end..].chars().next();
                    // Skip over existing closing bracket/quote
                    if range.is_empty()
                        && matches!(ch, ')' | ']' | '}' | '"' | '\'')
                        && next_ch == Some(ch)
                    {
                        editor.caret += ch.len_utf8();
                        editor.anchor = editor.caret;
                        outcome.cursor_moved = true;
                        editor.bump();
                    } else if let Some(close) = match ch {
                        '(' => Some(')'),
                        '[' => Some(']'),
                        '{' => Some('}'),
                        '"' if next_ch != Some('"') => Some('"'),
                        '\'' if next_ch != Some('\'') => Some('\''),
                        _ => None,
                    } {
                        if !range.is_empty() {
                            // Wrap selection
                            let selected = &text[range.clone()];
                            let wrapped = format!("{ch}{selected}{close}");
                            let start = range.start;
                            let end = start + 1 + selected.len();
                            let history = editor.undo_map.entry(tab_id.to_string()).or_default();
                            history.replace(
                                text,
                                &mut editor.caret,
                                &mut editor.anchor,
                                range,
                                &wrapped,
                                0,
                            );
                            editor.anchor = start + 1;
                            editor.caret = end;
                        } else {
                            let pair = format!("{ch}{close}");
                            let start = range.start;
                            let history = editor.undo_map.entry(tab_id.to_string()).or_default();
                            history.replace(
                                text,
                                &mut editor.caret,
                                &mut editor.anchor,
                                range,
                                &pair,
                                0,
                            );
                            editor.caret = start + 1;
                            editor.anchor = editor.caret;
                        }
                        editor.cached.ensure(text);
                        outcome.content_changed = true;
                        outcome.cursor_moved = true;
                        editor.bump();
                    } else {
                        let history = editor.undo_map.entry(tab_id.to_string()).or_default();
                        history.replace(
                            text,
                            &mut editor.caret,
                            &mut editor.anchor,
                            range,
                            &normalized,
                            1,
                        );
                        editor.cached.ensure(text);
                        outcome.content_changed = true;
                        outcome.cursor_moved = true;
                        if settings.autocomplete
                            && (ch.is_ascii_alphanumeric() || ch == '_' || ch == '<')
                        {
                            trigger_autocomplete(editor, text);
                        } else {
                            editor.autocomplete.open = false;
                        }
                        editor.bump();
                    }
                } else {
                    let history = editor.undo_map.entry(tab_id.to_string()).or_default();
                    history.replace(
                        text,
                        &mut editor.caret,
                        &mut editor.anchor,
                        range,
                        &normalized,
                        if pasted { 0 } else { 1 },
                    );
                    editor.cached.ensure(text);
                    editor.autocomplete.open = false;
                    outcome.content_changed = true;
                    outcome.cursor_moved = true;
                    editor.bump();
                }
                editor.preferred_x = None;
            }
        }
    }

    // Keep caret visible after keyboard edit/navigation
    if outcome.cursor_moved {
        editor.cached.ensure_visual(text, editor.wrap_cols);
        let vrow_idx = editor.cached.visual_row_of_offset(editor.caret);
        let vrow = editor.cached.visual_rows[vrow_idx];
        let caret_y = vrow_idx as f32 * line_h;
        let max_sy = (editor.cached.visual_row_count() as f32 * line_h + 24.0 - rect.h).max(0.0);
        if caret_y < editor.scroll_y {
            editor.scroll_y = caret_y;
        } else if caret_y + line_h > editor.scroll_y + rect.h {
            editor.scroll_y = (caret_y + line_h - rect.h).clamp(0.0, max_sy);
        }

        if settings.word_wrap {
            editor.scroll_x = 0.0;
        } else {
            let row_str = &text[vrow.start..vrow.end];
            let col_bytes = editor.caret.saturating_sub(vrow.start).min(row_str.len());
            let cx = fonts.measure_in(font, row_str, 0..col_bytes);
            if cx < editor.scroll_x {
                editor.scroll_x = (cx - 24.0).max(0.0);
            } else if cx > editor.scroll_x + code_w - 16.0 {
                editor.scroll_x = (cx - code_w + 24.0).max(0.0);
            }
        }
    }

    // Update IME caret rectangle
    if editor.focused {
        let vrow_idx = editor.cached.visual_row_of_offset(editor.caret);
        let vrow = editor.cached.visual_rows[vrow_idx];
        let row_str = &text[vrow.start..vrow.end];
        let col_bytes = editor.caret.saturating_sub(vrow.start).min(row_str.len());
        let cx = fonts.measure_in(font, row_str, 0..col_bytes);
        let local_x = (code_x - rect.x) + cx - editor.scroll_x;
        let local_y = vrow_idx as f32 * line_h - editor.scroll_y;
        ui.set_ime_caret(
            &resp,
            Rect::new(local_x.max(0.0), local_y.max(0.0), 2.0, line_h),
        );
    }

    // Render floating autocomplete popup if open
    if editor.autocomplete.open && !editor.autocomplete.items.is_empty() && editor.focused {
        let vrow_idx = editor.cached.visual_row_of_offset(editor.caret);
        let vrow = editor.cached.visual_rows[vrow_idx];
        let row_str = &text[vrow.start..vrow.end];
        let col_bytes = editor.caret.saturating_sub(vrow.start).min(row_str.len());
        let cx = fonts.measure_in(font, row_str, 0..col_bytes);
        let pop_x = (code_x + cx - editor.scroll_x).min(rect.right() - 220.0);
        let pop_y =
            (rect.y + (vrow_idx + 1) as f32 * line_h - editor.scroll_y).min(rect.bottom() - 180.0);
        let t = ui.theme();
        let count = editor.autocomplete.items.len().min(8);
        let mut chosen_idx = None;
        ui.overlay(Place::At(pop_x.max(rect.x), pop_y.max(rect.y)))
            .w(230)
            .p(4)
            .gap(1)
            .bg(t.surface)
            .border(1, t.border_strong)
            .rounded(t.radius)
            .shadow(16, 4, t.shadow)
            .children(|ui| {
                for idx in 0..count {
                    let item = &editor.autocomplete.items[idx];
                    let active = idx == editor.autocomplete.selected;
                    let r = ui
                        .row()
                        .w_fill()
                        .px(8)
                        .py(4)
                        .rounded(t.radius_sm)
                        .when(active, |r| r.bg(t.accent))
                        .children_with_response(|ui| {
                            ui.text(&item.display)
                                .mono()
                                .text_sm()
                                .text_color(if active {
                                    t.accent_foreground
                                } else {
                                    t.foreground
                                });
                        })
                        .1;
                    if r.clicked() {
                        chosen_idx = Some(idx);
                    }
                }
            });
        if let Some(idx) = chosen_idx
            && let Some(cand) = editor.autocomplete.items.get(idx).cloned()
        {
            let start = editor.caret.saturating_sub(editor.autocomplete.prefix_len);
            let end = editor.caret;
            let history = editor.undo_map.entry(tab_id.to_string()).or_default();
            history.replace(
                text,
                &mut editor.caret,
                &mut editor.anchor,
                start..end,
                &cand.insert_text,
                0,
            );
            editor.cached.ensure(text);
            editor.autocomplete.open = false;
            outcome.content_changed = true;
            outcome.cursor_moved = true;
            editor.bump();
        }
    }

    (resp, outcome)
}

fn trigger_autocomplete(editor: &mut EditorViewState, text: &str) {
    let ln = editor.cached.line_of_offset(editor.caret);
    let start = editor.cached.starts[ln];
    let before = &text[start..editor.caret];
    if let Some((prefix_len, items)) = collect_completions(text, before) {
        editor.autocomplete = AutocompletePopup {
            open: true,
            prefix_len,
            items,
            selected: 0,
        };
    } else {
        editor.autocomplete.open = false;
    }
}

fn move_vertical(
    editor: &mut EditorViewState,
    text: &str,
    fonts: &FontSystem,
    font: Font,
    delta: isize,
    extend: bool,
) {
    let total = editor.cached.visual_row_count();
    let vrow_idx = editor.cached.visual_row_of_offset(editor.caret);
    let target_vr = (vrow_idx as isize + delta).clamp(0, total.saturating_sub(1) as isize) as usize;
    let cur_row = editor.cached.visual_rows[vrow_idx];
    let cur_str = &text[cur_row.start..cur_row.end];
    let cur_col = editor.caret.saturating_sub(cur_row.start).min(cur_str.len());
    let target_x = *editor
        .preferred_x
        .get_or_insert_with(|| fonts.measure_in(font, cur_str, 0..cur_col));

    let next_row = editor.cached.visual_rows[target_vr];
    let next_str = &text[next_row.start..next_row.end];
    let idx = fonts.index_at(font, next_str, TextDirection::Ltr, target_x);
    editor.caret = next_row.start + idx;
    if !extend {
        editor.anchor = editor.caret;
    }
}

fn indent_or_unindent(
    editor: &mut EditorViewState,
    tab_id: &str,
    text: &mut String,
    tab_size: usize,
    unindent: bool,
) {
    let unit = " ".repeat(tab_size.clamp(1, 8));
    let sel = editor.selection_range();
    let start_ln = editor.cached.line_of_offset(sel.start);
    let mut end_ln = editor.cached.line_of_offset(sel.end);
    if end_ln > start_ln && sel.end == editor.cached.starts[end_ln] {
        end_ln -= 1;
    }

    if !editor.has_selection() && !unindent {
        let history = editor.undo_map.entry(tab_id.to_string()).or_default();
        history.replace(text, &mut editor.caret, &mut editor.anchor, sel, &unit, 0);
        return;
    }

    let block_start = editor.cached.starts[start_ln];
    let block_end = editor.cached.ends[end_ln];
    let block = &text[block_start..block_end];
    let mut replaced = String::new();
    for (idx, line) in block.split('\n').enumerate() {
        if idx > 0 {
            replaced.push('\n');
        }
        if unindent {
            let spaces = line.bytes().take(unit.len()).take_while(|&b| b == b' ').count();
            if spaces > 0 {
                replaced.push_str(&line[spaces..]);
            } else if line.starts_with('\t') {
                replaced.push_str(&line[1..]);
            } else {
                replaced.push_str(line);
            }
        } else {
            replaced.push_str(&unit);
            replaced.push_str(line);
        }
    }

    let new_end = block_start + replaced.len();
    let history = editor.undo_map.entry(tab_id.to_string()).or_default();
    history.replace(
        text,
        &mut editor.caret,
        &mut editor.anchor,
        block_start..block_end,
        &replaced,
        0,
    );
    editor.anchor = block_start;
    editor.caret = new_end;
}

fn toggle_line_comments(editor: &mut EditorViewState, tab_id: &str, text: &mut String) {
    let sel = editor.selection_range();
    let start_ln = editor.cached.line_of_offset(sel.start);
    let mut end_ln = editor.cached.line_of_offset(sel.end);
    if end_ln > start_ln && sel.end == editor.cached.starts[end_ln] {
        end_ln -= 1;
    }

    let block_start = editor.cached.starts[start_ln];
    let block_end = editor.cached.ends[end_ln];
    let block = &text[block_start..block_end];
    let lines: Vec<&str> = block.split('\n').collect();
    let all_commented = lines
        .iter()
        .all(|l| l.trim().is_empty() || l.trim_start().starts_with("//"));

    let mut replaced = String::new();
    for (idx, line) in lines.iter().enumerate() {
        if idx > 0 {
            replaced.push('\n');
        }
        if all_commented {
            if let Some(pos) = line.find("// ") {
                replaced.push_str(&line[..pos]);
                replaced.push_str(&line[pos + 3..]);
            } else if let Some(pos) = line.find("//") {
                replaced.push_str(&line[..pos]);
                replaced.push_str(&line[pos + 2..]);
            } else {
                replaced.push_str(line);
            }
        } else {
            let ws = line.len() - line.trim_start().len();
            replaced.push_str(&line[..ws]);
            replaced.push_str("// ");
            replaced.push_str(&line[ws..]);
        }
    }

    let new_end = block_start + replaced.len();
    let history = editor.undo_map.entry(tab_id.to_string()).or_default();
    history.replace(
        text,
        &mut editor.caret,
        &mut editor.anchor,
        block_start..block_end,
        &replaced,
        0,
    );
    if start_ln == end_ln && !editor.has_selection() {
        editor.anchor = new_end;
        editor.caret = new_end;
    } else {
        editor.anchor = block_start;
        editor.caret = new_end;
    }
}

fn move_lines(editor: &mut EditorViewState, tab_id: &str, text: &mut String, dir: isize) {
    let sel = editor.selection_range();
    let start_ln = editor.cached.line_of_offset(sel.start);
    let mut end_ln = editor.cached.line_of_offset(sel.end);
    if end_ln > start_ln && sel.end == editor.cached.starts[end_ln] {
        end_ln -= 1;
    }
    let total = editor.cached.line_count();
    if dir < 0 && start_ln == 0 {
        return;
    }
    if dir > 0 && end_ln + 1 >= total {
        return;
    }

    if dir < 0 {
        let swap_start = editor.cached.starts[start_ln - 1];
        let swap_end = editor.cached.ends[start_ln - 1];
        let swap_txt = text[swap_start..swap_end].to_string();
        let block_start = editor.cached.starts[start_ln];
        let block_end = editor.cached.ends[end_ln];
        let block_txt = text[block_start..block_end].to_string();
        let replacement = format!("{block_txt}\n{swap_txt}");
        let history = editor.undo_map.entry(tab_id.to_string()).or_default();
        history.replace(
            text,
            &mut editor.caret,
            &mut editor.anchor,
            swap_start..block_end,
            &replacement,
            0,
        );
        editor.anchor = swap_start;
        editor.caret = swap_start + block_txt.len();
    } else {
        let block_start = editor.cached.starts[start_ln];
        let block_end = editor.cached.ends[end_ln];
        let block_txt = text[block_start..block_end].to_string();
        let swap_start = editor.cached.starts[end_ln + 1];
        let swap_end = editor.cached.ends[end_ln + 1];
        let swap_txt = text[swap_start..swap_end].to_string();
        let replacement = format!("{swap_txt}\n{block_txt}");
        let history = editor.undo_map.entry(tab_id.to_string()).or_default();
        history.replace(
            text,
            &mut editor.caret,
            &mut editor.anchor,
            block_start..swap_end,
            &replacement,
            0,
        );
        let new_start = block_start + swap_txt.len() + 1;
        editor.anchor = new_start;
        editor.caret = new_start + block_txt.len();
    }
}

fn duplicate_lines(editor: &mut EditorViewState, tab_id: &str, text: &mut String, dir: isize) {
    let sel = editor.selection_range();
    let start_ln = editor.cached.line_of_offset(sel.start);
    let mut end_ln = editor.cached.line_of_offset(sel.end);
    if end_ln > start_ln && sel.end == editor.cached.starts[end_ln] {
        end_ln -= 1;
    }
    let block_start = editor.cached.starts[start_ln];
    let block_end = editor.cached.ends[end_ln];
    let block_txt = text[block_start..block_end].to_string();

    let history = editor.undo_map.entry(tab_id.to_string()).or_default();
    if dir < 0 {
        let insert = format!("{block_txt}\n");
        history.replace(
            text,
            &mut editor.caret,
            &mut editor.anchor,
            block_start..block_start,
            &insert,
            0,
        );
        editor.anchor = block_start;
        editor.caret = block_start + block_txt.len();
    } else {
        let insert = format!("\n{block_txt}");
        history.replace(
            text,
            &mut editor.caret,
            &mut editor.anchor,
            block_end..block_end,
            &insert,
            0,
        );
        editor.anchor = block_end + 1;
        editor.caret = block_end + 1 + block_txt.len();
    }
}

fn delete_lines(editor: &mut EditorViewState, tab_id: &str, text: &mut String) {
    let sel = editor.selection_range();
    let start_ln = editor.cached.line_of_offset(sel.start);
    let mut end_ln = editor.cached.line_of_offset(sel.end);
    if end_ln > start_ln && sel.end == editor.cached.starts[end_ln] {
        end_ln -= 1;
    }
    let total = editor.cached.line_count();
    let range = if total == 1 {
        0..text.len()
    } else if end_ln + 1 < total {
        editor.cached.starts[start_ln]..editor.cached.starts[end_ln + 1]
    } else {
        editor.cached.ends[start_ln - 1]..editor.cached.ends[end_ln]
    };
    let target_pos = range.start;
    let history = editor.undo_map.entry(tab_id.to_string()).or_default();
    history.replace(text, &mut editor.caret, &mut editor.anchor, range, "", 0);
    editor.caret = target_pos.min(text.len());
    editor.anchor = editor.caret;
}

fn prev_word_boundary_same(text: &str, pos: usize) -> usize {
    let mut p = pos;
    let is_word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    while p > 0 {
        let prev = prev_grapheme(text, p);
        let ch = text[prev..].chars().next().unwrap_or(' ');
        if !is_word(ch) {
            break;
        }
        p = prev;
    }
    p
}

fn next_word_boundary_same(text: &str, pos: usize) -> usize {
    let mut p = pos;
    let is_word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    while p < text.len() {
        let ch = text[p..].chars().next().unwrap_or(' ');
        if !is_word(ch) {
            break;
        }
        p = next_grapheme(text, p);
    }
    p
}

#[allow(clippy::too_many_arguments)]
pub fn paint_editor(
    frame: &mut Frame<'_>,
    rect: Rect,
    editor: &mut EditorViewState,
    tab_name: &str,
    text: &str,
    settings: &Settings,
    dark: bool,
    diagnostics: &[Diagnostic],
    breakpoints: &BTreeSet<u32>,
    debug_line: Option<(&str, usize)>,
    find_query: &str,
) {
    editor.cached.ensure(text);
    editor.clamp_to(text);

    let bg = if dark {
        Color::hex(0x0f172a)
    } else {
        Color::hex(0xffffff)
    };
    let bg_gutter = bg;
    let bg_active_line = if dark {
        Color::hex(0x172236)
    } else {
        Color::hex(0xf1f5f9)
    };
    let text_subtle = if dark {
        Color::hex(0x64748b)
    } else {
        Color::hex(0x94a3b8)
    };
    let sel_color = if dark {
        Color::hex(0x38bdf8).alpha(0.34)
    } else {
        Color::hex(0x2563eb).alpha(0.18)
    };
    let bracket_bg = if dark {
        Color::hex(0x60a5fa).alpha(0.28)
    } else {
        Color::hex(0x2563eb).alpha(0.16)
    };
    let caret_color = if dark {
        Color::hex(0xe2e8f0)
    } else {
        Color::hex(0x0f172a)
    };

    frame.rect(rect, bg);

    let font_size = settings.font_size.clamp(11.0, 26.0);
    let font = Font::mono(font_size);
    let ln_font = Font::mono((font_size * 0.88).max(10.0));
    let metrics = frame.metrics(font);
    let line_h = EditorViewState::line_height(font_size);
    let baseline_off = ((line_h - (metrics.ascent + metrics.descent)) * 0.5 + metrics.ascent).round();

    let gutter_w = editor.gutter_width_frame(frame, font_size);
    let gutter_rect = Rect::new(rect.x, rect.y, gutter_w, rect.h);
    let code_x = rect.x + gutter_w + 8.0;
    let code_rect = Rect::new(
        rect.x + gutter_w,
        rect.y,
        (rect.w - gutter_w).max(0.0),
        rect.h,
    );
    let code_w = (rect.w - gutter_w - 16.0).max(40.0);
    let approx_char_w = metrics.cell.max(font_size * 0.6);
    let wrap_cols = if settings.word_wrap {
        if editor.wrap_cols > 0 {
            editor.wrap_cols
        } else {
            ((code_w - 14.0) / approx_char_w).floor().max(12.0) as usize
        }
    } else {
        0
    };
    editor.cached.ensure_visual(text, wrap_cols);

    let total_rows = editor.cached.visual_row_count();
    let first_vis = ((editor.scroll_y / line_h).floor() as usize).min(total_rows.saturating_sub(1));
    let vis_count = (rect.h / line_h).ceil() as usize + 2;
    let last_vis = (first_vis + vis_count).min(total_rows.saturating_sub(1));

    let caret_line = editor.cached.line_of_offset(editor.caret);
    let caret_vrow = editor.cached.visual_row_of_offset(editor.caret);
    let sel_range = editor.selection_range();
    let has_sel = editor.has_selection();
    let tab_low = tab_name.to_ascii_lowercase();
    let palette = SyntaxPalette::for_theme(dark);
    let matching = if editor.focused {
        find_matching_bracket(text, editor.caret)
    } else {
        None
    };

    let find_low = find_query.to_ascii_lowercase();

    // Index diagnostics on visible lines
    let mut line_diags: HashMap<usize, bool> = HashMap::new(); // 1-based -> is_warning (false = error wins)
    if settings.highlight_errors {
        for d in diagnostics {
            if d.file.to_ascii_lowercase() == tab_low {
                line_diags
                    .entry(d.line)
                    .and_modify(|w| {
                        if !d.is_warning {
                            *w = false;
                        }
                    })
                    .or_insert(d.is_warning);
            }
        }
    }

    let debug_ln_1 = debug_line.and_then(|(f, ln)| {
        let base = f.rsplit(['\\', '/']).next().unwrap_or(f).to_ascii_lowercase();
        if base.is_empty() || base == tab_low {
            Some(ln)
        } else {
            None
        }
    });

    // 1. Code area backgrounds & highlights
    frame.within(code_rect, |frame| {
        for vr in first_vis..=last_vis {
            let vrow = editor.cached.visual_rows[vr];
            let ln = vrow.line_idx;
            let y = rect.y + vr as f32 * line_h - editor.scroll_y;
            let row_rect = Rect::new(code_rect.x, y, code_rect.w, line_h);
            let ln_1 = ln + 1;

            if Some(ln_1) == debug_ln_1 {
                frame.rect(row_rect, Color::hex(0xeab308).alpha(0.22));
                frame.rect(Rect::new(code_rect.x, y, 3.0, line_h), Color::hex(0xeab308));
            } else if let Some(&is_warn) = line_diags.get(&ln_1) {
                let c = if is_warn {
                    Color::hex(0xd97706)
                } else {
                    Color::hex(0xdc2626)
                };
                frame.rect(row_rect, c.alpha(0.11));
                frame.rect(Rect::new(code_rect.x, y, 3.0, line_h), c);
            } else if ln == caret_line && !has_sel {
                frame.rect(row_rect, bg_active_line);
            }

            let l_start = editor.cached.starts[ln];
            let l_end = editor.cached.ends[ln];
            let line_str = &text[l_start..l_end];
            let seg_rel_s = vrow.start - l_start;
            let seg_rel_e = vrow.end - l_start;
            let row_str = &text[vrow.start..vrow.end];

            // Find query highlights
            if !find_low.is_empty() {
                let line_low = line_str.to_ascii_lowercase();
                let mut search_from = 0;
                while let Some(pos) = line_low[search_from..].find(&find_low) {
                    let ms = search_from + pos;
                    let me = (ms + find_low.len()).min(line_str.len());
                    let cs = ms.max(seg_rel_s);
                    let ce = me.min(seg_rel_e);
                    if cs < ce
                        && row_str.is_char_boundary(cs - seg_rel_s)
                        && row_str.is_char_boundary(ce - seg_rel_s)
                    {
                        let x0 = frame.measure_in(font, row_str, 0..(cs - seg_rel_s));
                        let x1 = frame.measure_in(font, row_str, 0..(ce - seg_rel_s));
                        frame.rounded(
                            Rect::new(
                                code_x + x0 - editor.scroll_x,
                                y + 1.0,
                                (x1 - x0).max(2.0),
                                line_h - 2.0,
                            ),
                            2.0,
                            Color::hex(0xf59e0b).alpha(0.32),
                        );
                    }
                    search_from = ms + 1;
                }
            }

            // Selection highlight
            if has_sel && sel_range.start <= vrow.end && sel_range.end >= vrow.start {
                let s = sel_range.start.max(vrow.start) - vrow.start;
                let e = sel_range.end.min(vrow.end) - vrow.start;
                let x0 = frame.measure_in(font, row_str, 0..s);
                let mut x1 = frame.measure_in(font, row_str, 0..e);
                if sel_range.end > vrow.end {
                    x1 += frame.metrics(font).cell.max(6.0);
                }
                if x1 > x0 {
                    frame.rect(
                        Rect::new(code_x + x0 - editor.scroll_x, y, x1 - x0, line_h),
                        sel_color,
                    );
                }
            }

            // Matching bracket highlight
            if let Some((b1, b2)) = matching {
                for bpos in [b1, b2] {
                    if bpos >= vrow.start && bpos < vrow.end {
                        let rel = bpos - vrow.start;
                        if row_str.is_char_boundary(rel) && row_str.is_char_boundary(rel + 1) {
                            let x0 = frame.measure_in(font, row_str, 0..rel);
                            let x1 = frame.measure_in(font, row_str, 0..rel + 1);
                            frame.rounded(
                                Rect::new(
                                    code_x + x0 - editor.scroll_x,
                                    y + 1.0,
                                    (x1 - x0).max(6.0),
                                    line_h - 2.0,
                                ),
                                2.0,
                                bracket_bg,
                            );
                        }
                    }
                }
            }

            // Syntax-colored tokens sliced to this visual segment
            let baseline = y + baseline_off;
            let tokens = &editor.cached.tokens[ln];
            for tok in tokens {
                let rs = tok.range.start.max(seg_rel_s);
                let re = tok.range.end.min(seg_rel_e);
                if rs < re {
                    let local_s = rs - seg_rel_s;
                    let local_e = re - seg_rel_s;
                    let x_off = frame.measure_in(font, row_str, 0..local_s);
                    let color = palette.color_of(tok.kind);
                    frame.text_in(
                        font,
                        (code_x + x_off - editor.scroll_x, baseline),
                        row_str,
                        local_s..local_e,
                        color,
                        code_rect,
                    );
                }
            }

            // Caret & IME preedit on caret visual row
            if editor.focused && vr == caret_vrow {
                let col_bytes = editor.caret.saturating_sub(vrow.start).min(row_str.len());
                let cx = frame.measure_in(font, row_str, 0..col_bytes);
                let draw_x = code_x + cx - editor.scroll_x;
                if !editor.preedit.is_empty() {
                    let pw = frame.measure(font, &editor.preedit);
                    frame.rect(Rect::new(draw_x, y, pw, line_h), bg);
                    frame.text(font, (draw_x, baseline), &editor.preedit, caret_color, code_rect);
                    frame.rect(
                        Rect::new(draw_x, y + line_h - 2.0, pw, 1.5),
                        caret_color,
                    );
                } else {
                    frame.rect(
                        Rect::new(draw_x, y + 2.0, 2.0, line_h - 4.0),
                        caret_color,
                    );
                }
            }
        }
    });

    // 2. Gutters (drawn over scrolled code so horizontal scrolling never bleeds into gutter)
    frame.within(gutter_rect, |frame| {
        frame.rect(gutter_rect, bg_gutter);
        let ln_metrics = frame.metrics(ln_font);
        let ln_base_off =
            ((line_h - (ln_metrics.ascent + ln_metrics.descent)) * 0.5 + ln_metrics.ascent).round();

        for vr in first_vis..=last_vis {
            let vrow = editor.cached.visual_rows[vr];
            if !vrow.is_first_of_line {
                continue;
            }
            let ln = vrow.line_idx;
            let y = rect.y + vr as f32 * line_h - editor.scroll_y;
            let ln_1 = (ln + 1) as u32;

            // Breakpoint dot
            if breakpoints.contains(&ln_1) {
                let cx = rect.x + 8.0;
                let cy = y + line_h * 0.5;
                frame.rounded(
                    Rect::new(cx - 4.5, cy - 4.5, 9.0, 9.0),
                    4.5,
                    Color::hex(0xe11d48),
                );
            }

            // Line number
            let label = format!("{ln_1}");
            let lw = frame.measure(ln_font, &label);
            let lx = rect.x + gutter_w - 16.0 - lw;
            let ln_col = if ln == caret_line {
                caret_color
            } else {
                text_subtle
            };
            frame.text(
                ln_font,
                (lx, y + ln_base_off),
                &label,
                ln_col,
                gutter_rect,
            );

            // Diagnostic gutter marker
            if let Some(&is_warn) = line_diags.get(&(ln_1 as usize)) {
                let cx = rect.x + gutter_w - 8.0;
                let cy = y + line_h * 0.5;
                if is_warn {
                    frame.polygon(
                        &[(cx, cy - 4.5), (cx + 4.5, cy + 4.0), (cx - 4.5, cy + 4.0)],
                        Color::hex(0xd97706),
                        gutter_rect,
                    );
                } else {
                    frame.rounded(
                        Rect::new(cx - 4.0, cy - 4.0, 8.0, 8.0),
                        4.0,
                        Color::hex(0xdc2626),
                    );
                }
            }
        }
    });

    // 3. Subtle overlay scrollbars (highlighted when dragging)
    let base_alpha = if dark { 0.32 } else { 0.28 };
    let v_alpha = if editor.drag_vbar.is_some() { 0.65 } else { base_alpha };
    let h_alpha = if editor.drag_hbar.is_some() { 0.65 } else { base_alpha };
    let thumb_base = if dark {
        Color::hex(0x94a3b8)
    } else {
        Color::hex(0x64748b)
    };
    let content_h = total_rows as f32 * line_h + 24.0;
    if content_h > rect.h && rect.h > 20.0 {
        let thumb_h = ((rect.h / content_h) * rect.h).max(24.0).min(rect.h);
        let max_sy = (content_h - rect.h).max(1.0);
        let thumb_y = rect.y + (editor.scroll_y / max_sy) * (rect.h - thumb_h);
        frame.rounded(
            Rect::new(rect.right() - 8.0, thumb_y + 2.0, 6.0, thumb_h - 4.0),
            3.0,
            thumb_base.alpha(v_alpha),
        );
    }

    if !settings.word_wrap {
        let content_w = (editor.cached.max_line_chars as f32 + 6.0) * approx_char_w;
        if content_w > code_w && code_w > 24.0 {
            let thumb_w = ((code_w / content_w) * code_w).max(24.0).min(code_w);
            let max_sx = (content_w - code_w).max(1.0);
            let thumb_x = code_rect.x + (editor.scroll_x / max_sx) * (code_w - thumb_w);
            frame.rounded(
                Rect::new(thumb_x + 2.0, rect.bottom() - 8.0, thumb_w - 4.0, 6.0),
                3.0,
                thumb_base.alpha(h_alpha),
            );
        }
    }
}
