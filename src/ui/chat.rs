//! The message view: one text buffer per conversation, laid out in columns
//! (time, nickname, text), with IRC formatting, clickable links and scrolling
//! that follows new messages unless the user scrolled up.

use std::cell::Cell;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;

use chat_app::irc::format::{self, Color, Style};
use chat_app::model::{BufferId, Line, LineKind};
use chrono::{DateTime, Local, NaiveDate};
use gtk::prelude::*;
use gtk::{gdk, gio, glib, pango};

use super::palette::{self, NICK_COLORS};

/// Lines kept per conversation; older ones are dropped in batches.
const MAX_LINES: i32 = 5000;
const TRIM_BATCH: i32 = 500;
/// Longer nicknames are shortened in the nickname column.
const MAX_NICK_CHARS: usize = 16;
/// Sample text that sets the width of the nickname column.
const NICK_COLUMN: &str = "abcdefghijklmn";
const COLUMN_GAP: i32 = 12;
/// Mark at the end of every conversation's text.
const END_MARK: &str = "end";

struct Text {
    buffer: gtk::TextBuffer,
    last_date: Option<NaiveDate>,
    /// Every line, oldest first, so history can be slotted in by time.
    blocks: VecDeque<Block>,
}

/// One line in a conversation, with the day heading that opens it, if any.
struct Block {
    time: DateTime<Local>,
    /// Where the block starts: its day heading when it has one, else the line.
    start: gtk::TextMark,
    headed: bool,
}

struct Tags {
    line: gtk::TextTag,
    event_line: gtk::TextTag,
    time: gtk::TextTag,
    mark: gtk::TextTag,
    event: gtk::TextTag,
    nicks: Vec<gtk::TextTag>,
    own_nick: gtk::TextTag,
    action: gtk::TextTag,
    notice: gtk::TextTag,
    error: gtk::TextTag,
    day: gtk::TextTag,
    bold: gtk::TextTag,
    italic: gtk::TextTag,
    underline: gtk::TextTag,
    strikethrough: gtk::TextTag,
    monospace: gtk::TextTag,
    link: gtk::TextTag,
    mention: gtk::TextTag,
    assistant: gtk::TextTag,
    preview_title: gtk::TextTag,
}

pub struct ChatView {
    pub scroller: gtk::ScrolledWindow,
    pub view: gtk::TextView,
    table: gtk::TextTagTable,
    tags: Tags,
    colors: HashMap<String, gtk::TextTag>,
    texts: HashMap<BufferId, Text>,
    blank: gtk::TextBuffer,
    /// Whether the view follows new lines; scrolling up stops it.
    follow: Rc<Cell<bool>>,
    dark: bool,
    show_time: bool,
}

impl ChatView {
    pub fn new(dark: bool) -> Self {
        let table = gtk::TextTagTable::new();
        let tags = {
            let add = |tag: gtk::TextTag| {
                table.add(&tag);
                tag
            };
            let named = |name: &str| gtk::TextTag::builder().name(name).build();
            Tags {
                line: add(gtk::TextTag::builder()
                    .name("line")
                    .pixels_above_lines(1)
                    .pixels_below_lines(1)
                    .build()),
                event_line: add(named("event-line")),
                time: add(named("time")),
                mark: add(named("mark")),
                event: add(named("event")),
                nicks: (0..NICK_COLORS)
                    .map(|index| {
                        add(gtk::TextTag::builder()
                            .name(format!("nick-{index}"))
                            .weight(700)
                            .build())
                    })
                    .collect(),
                own_nick: add(gtk::TextTag::builder().name("own-nick").weight(700).build()),
                action: add(gtk::TextTag::builder()
                    .name("action")
                    .style(pango::Style::Italic)
                    .build()),
                notice: add(named("notice")),
                error: add(named("error")),
                day: add(gtk::TextTag::builder()
                    .name("day")
                    .justification(gtk::Justification::Center)
                    .pixels_above_lines(12)
                    .pixels_below_lines(6)
                    .weight(600)
                    .scale(0.9)
                    .build()),
                bold: add(gtk::TextTag::builder().name("bold").weight(700).build()),
                italic: add(gtk::TextTag::builder()
                    .name("italic")
                    .style(pango::Style::Italic)
                    .build()),
                underline: add(gtk::TextTag::builder()
                    .name("underline")
                    .underline(pango::Underline::Single)
                    .build()),
                strikethrough: add(gtk::TextTag::builder()
                    .name("strikethrough")
                    .strikethrough(true)
                    .build()),
                monospace: add(gtk::TextTag::builder()
                    .name("monospace")
                    .family("monospace")
                    .build()),
                link: add(gtk::TextTag::builder()
                    .name("link")
                    .underline(pango::Underline::Single)
                    .build()),
                mention: add(named("mention")),
                assistant: add(gtk::TextTag::builder()
                    .name("assistant")
                    .weight(700)
                    .build()),
                preview_title: add(gtk::TextTag::builder()
                    .name("preview-title")
                    .weight(600)
                    .build()),
            }
        };

        let blank = gtk::TextBuffer::new(Some(&table));
        let view = gtk::TextView::builder()
            .buffer(&blank)
            .editable(false)
            .cursor_visible(false)
            .wrap_mode(gtk::WrapMode::WordChar)
            .left_margin(14)
            .right_margin(14)
            .top_margin(10)
            .bottom_margin(10)
            .css_classes(["chat-view"])
            .build();
        let scroller = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .hexpand(true)
            .child(&view)
            .build();

        let chat = Self {
            scroller,
            view,
            table,
            tags,
            colors: HashMap::new(),
            texts: HashMap::new(),
            blank,
            follow: Rc::new(Cell::new(true)),
            dark,
            show_time: true,
        };
        chat.apply_theme();
        chat.follow_new_lines();
        chat.open_links();
        chat
    }

    /// Shows the conversation `id`, scrolled to its newest line.
    pub fn show(&mut self, id: BufferId) {
        let buffer = self.text(id);
        self.follow.set(true);
        self.view.set_buffer(Some(&buffer));
        scroll_to_end(&self.view);
    }

    /// Shows nothing.
    pub fn show_none(&self) {
        self.view.set_buffer(Some(&self.blank));
    }

    pub fn clear(&mut self, id: BufferId) {
        if let Some(text) = self.texts.get_mut(&id) {
            for block in text.blocks.drain(..) {
                text.buffer.delete_mark(&block.start);
            }
            text.buffer.set_text("");
            text.last_date = None;
        }
    }

    pub fn remove(&mut self, id: BufferId) {
        if let Some(text) = self.texts.remove(&id)
            && self.view.buffer() == text.buffer
        {
            self.show_none();
        }
    }

    pub fn set_dark(&mut self, dark: bool) {
        self.dark = dark;
        self.apply_theme();
    }

    pub fn set_show_time(&mut self, show: bool) {
        self.show_time = show;
        self.tags.time.set_invisible(!show);
        self.relayout();
    }

    pub fn set_show_events(&self, show: bool) {
        self.tags.event_line.set_invisible(!show);
    }

    /// The font the messages use now, as a font description.
    pub fn current_font(&self) -> Option<pango::FontDescription> {
        self.view.pango_context().font_description()
    }

    /// Sizes the time and nickname columns for the current font.
    pub fn relayout(&self) {
        let width = |text: &str| self.view.create_pango_layout(Some(text)).pixel_size().0;
        let time = if self.show_time {
            width("00:00") + COLUMN_GAP
        } else {
            0
        };
        let nick_end = time + width(NICK_COLUMN);
        let text_start = nick_end + COLUMN_GAP;
        let mut tabs = pango::TabArray::new(2, true);
        tabs.set_tab(0, pango::TabAlign::Right, nick_end);
        tabs.set_tab(1, pango::TabAlign::Left, text_start);
        self.view.set_tabs(&tabs);
        // Wrapped lines continue under the message text.
        self.tags.line.set_indent(-text_start);
    }

    /// Scrolls by `pages` screens; negative goes up.
    pub fn scroll_page(&self, pages: f64) {
        let adjustment = self.scroller.vadjustment();
        if pages < 0.0 && adjustment.value() > adjustment.lower() {
            self.follow.set(false);
        }
        let target = adjustment.value() + pages * adjustment.page_size() * 0.9;
        adjustment.set_value(target.clamp(
            adjustment.lower(),
            adjustment.upper() - adjustment.page_size(),
        ));
    }

    /// Adds a line to a conversation: at the end, or for history from the
    /// server, where its time puts it among the lines already there.
    pub fn append(&mut self, id: BufferId, line: &Line) {
        let buffer = self.text(id);
        if !(line.history && self.insert_earlier(id, &buffer, line)) {
            let date = line.time.date_naive();
            let new_day = self
                .texts
                .get(&id)
                .is_none_or(|text| text.last_date != Some(date));
            let mut end = buffer.end_iter();
            let start = buffer.create_mark(None, &end, true);
            if new_day {
                self.write_heading(&buffer, &mut end, line);
            }
            self.write_line(&buffer, &mut end, line);
            if let Some(text) = self.texts.get_mut(&id) {
                text.last_date = Some(date);
                text.blocks.push_back(Block {
                    time: line.time,
                    start,
                    headed: new_day,
                });
                trim(text);
            }
        }
        if self.follow.get() && self.view.buffer() == buffer {
            scroll_to_end(&self.view);
        }
    }

    /// Writes a history line before the first line that is newer, keeping
    /// day headings right. Returns false when it belongs at the end.
    fn insert_earlier(&mut self, id: BufferId, buffer: &gtk::TextBuffer, line: &Line) -> bool {
        let Some(text) = self.texts.get(&id) else {
            return false;
        };
        let index = text.blocks.partition_point(|block| block.time <= line.time);
        let Some(next) = text.blocks.get(index) else {
            return false;
        };
        let date = line.time.date_naive();
        let previous_date = index
            .checked_sub(1)
            .and_then(|i| text.blocks.get(i))
            .map(|block| block.time.date_naive());
        let next_mark = next.start.clone();
        // A line from the day the next block opens goes under its heading,
        // which then opens this line's block instead.
        let take_heading = next.headed && next.time.date_naive() == date;
        let headed = !take_heading && previous_date != Some(date);

        let mut iter = buffer.iter_at_mark(&next_mark);
        if take_heading {
            iter.forward_line();
        }
        let start = buffer.create_mark(None, &iter, true);
        let heading_start = iter.offset();
        if headed {
            self.write_heading(buffer, &mut iter, line);
        }
        let line_start = iter.offset();
        let time_end = self.write_line(buffer, &mut iter, line);
        // Text written where the next line's styles begin takes those styles
        // on; strip what belongs to the next line.
        let tags = &self.tags;
        let heading = buffer.iter_at_offset(heading_start);
        let body = buffer.iter_at_offset(line_start);
        let after_time = buffer.iter_at_offset(time_end);
        for tag in [&tags.line, &tags.event_line, &tags.mention, &tags.time] {
            buffer.remove_tag(tag, &heading, &body);
        }
        buffer.remove_tag(&tags.day, &body, &iter);
        buffer.remove_tag(&tags.time, &after_time, &iter);
        if !line.kind.is_event() {
            buffer.remove_tag(&tags.event_line, &body, &iter);
        }
        if !line.highlight {
            buffer.remove_tag(&tags.mention, &body, &iter);
        }
        // The next block now starts after what was written.
        if take_heading {
            buffer.move_mark(&start, &buffer.iter_at_mark(&next_mark));
        }
        buffer.move_mark(&next_mark, &iter);
        if let Some(text) = self.texts.get_mut(&id) {
            if take_heading {
                text.blocks[index].headed = false;
            }
            text.blocks.insert(
                index,
                Block {
                    time: line.time,
                    start,
                    headed: headed || take_heading,
                },
            );
            trim(text);
        }
        true
    }

    fn write_heading(&self, buffer: &gtk::TextBuffer, iter: &mut gtk::TextIter, line: &Line) {
        let label = line.time.format("%A, %-d %B %Y").to_string();
        buffer.insert_with_tags(iter, &format!("{label}\n"), &[&self.tags.day]);
    }

    /// Writes one line at `iter`, leaving `iter` after it. Returns where
    /// the time column ends.
    fn write_line(
        &mut self,
        buffer: &gtk::TextBuffer,
        iter: &mut gtk::TextIter,
        line: &Line,
    ) -> i32 {
        let start = iter.offset();
        buffer.insert_with_tags(
            iter,
            &format!("{}\t", line.time.format("%H:%M")),
            &[&self.tags.time],
        );
        let time_end = iter.offset();
        self.insert_who(buffer, iter, line);
        buffer.insert(iter, "\t");
        let mut parts = line.text.split('\n');
        self.insert_body(buffer, iter, line, parts.next().unwrap_or_default());
        for part in parts {
            buffer.insert(iter, "\n\t\t");
            self.insert_continuation(buffer, iter, line, part);
        }
        buffer.insert(iter, "\n");

        let first = buffer.iter_at_offset(start);
        buffer.apply_tag(&self.tags.line, &first, iter);
        if line.kind.is_event() {
            buffer.apply_tag(&self.tags.event_line, &first, iter);
        }
        if line.highlight {
            buffer.apply_tag(&self.tags.mention, &first, iter);
        }
        time_end
    }

    fn text(&mut self, id: BufferId) -> gtk::TextBuffer {
        self.texts
            .entry(id)
            .or_insert_with(|| {
                let buffer = gtk::TextBuffer::new(Some(&self.table));
                // Stays at the end as text is added: "scroll to the newest line".
                buffer.create_mark(Some(END_MARK), &buffer.end_iter(), false);
                Text {
                    buffer,
                    last_date: None,
                    blocks: VecDeque::new(),
                }
            })
            .buffer
            .clone()
    }

    fn nick_tag(&self, nick: &str, own: bool) -> gtk::TextTag {
        if own {
            self.tags.own_nick.clone()
        } else {
            self.tags.nicks[chat_app::model::nick_color_index(nick, NICK_COLORS)].clone()
        }
    }

    /// The nickname column: who spoke, or a mark for events.
    fn insert_who(&self, buffer: &gtk::TextBuffer, iter: &mut gtk::TextIter, line: &Line) {
        let nick = line.nick.as_deref().unwrap_or_default();
        match line.kind {
            LineKind::Message if !nick.is_empty() => {
                let tag = self.nick_tag(nick, line.from_self);
                buffer.insert_with_tags(iter, &shorten(nick), &[&tag]);
            }
            LineKind::Notice if !nick.is_empty() => {
                buffer.insert_with_tags(
                    iter,
                    &format!("-{}-", shorten(nick)),
                    &[&self.tags.notice],
                );
            }
            LineKind::Error => buffer.insert_with_tags(iter, "!", &[&self.tags.error]),
            LineKind::Assistant => buffer.insert_with_tags(iter, "✦", &[&self.tags.assistant]),
            kind => {
                let mark = match kind {
                    LineKind::Action => "*",
                    LineKind::Join => "→",
                    LineKind::Preview => "↳",
                    LineKind::Part | LineKind::Quit | LineKind::Kick => "←",
                    _ => "•",
                };
                buffer.insert_with_tags(iter, mark, &[&self.tags.mark]);
            }
        }
    }

    fn insert_body(
        &mut self,
        buffer: &gtk::TextBuffer,
        iter: &mut gtk::TextIter,
        line: &Line,
        text: &str,
    ) {
        let nick = line.nick.as_deref().unwrap_or_default();
        match line.kind {
            LineKind::Message | LineKind::Notice | LineKind::Info | LineKind::Assistant => {
                self.insert_formatted(buffer, iter, text, &[]);
            }
            LineKind::Action => {
                let action = self.tags.action.clone();
                let nick_tag = self.nick_tag(nick, line.from_self);
                buffer.insert_with_tags(iter, &format!("{nick} "), &[&action, &nick_tag]);
                self.insert_formatted(buffer, iter, text, &[action]);
            }
            LineKind::Error => {
                let error = self.tags.error.clone();
                self.insert_formatted(buffer, iter, text, &[error]);
            }
            LineKind::Preview => {
                // "Title · Site — description": the title stands out.
                let event = self.tags.event.clone();
                let (title, rest) = match text.split_once(" — ") {
                    Some((title, description)) => (title, format!(" — {description}")),
                    None => (text, String::new()),
                };
                let title_tag = self.tags.preview_title.clone();
                self.insert_formatted(buffer, iter, title, &[title_tag]);
                self.insert_formatted(buffer, iter, &rest, &[event]);
            }
            _ => {
                // Events: the nickname in its colour, the rest dimmed.
                let event = self.tags.event.clone();
                match text.strip_prefix(nick).filter(|_| !nick.is_empty()) {
                    Some(rest) => {
                        let nick_tag = self.nick_tag(nick, line.from_self);
                        buffer.insert_with_tags(iter, nick, &[&nick_tag]);
                        self.insert_formatted(buffer, iter, rest, &[event]);
                    }
                    None => self.insert_formatted(buffer, iter, text, &[event]),
                }
            }
        }
    }

    /// Further lines of a multi-line message, in the message's style.
    fn insert_continuation(
        &mut self,
        buffer: &gtk::TextBuffer,
        iter: &mut gtk::TextIter,
        line: &Line,
        text: &str,
    ) {
        let base = match line.kind {
            LineKind::Action => vec![self.tags.action.clone()],
            LineKind::Error => vec![self.tags.error.clone()],
            LineKind::Message | LineKind::Notice | LineKind::Info | LineKind::Assistant => {
                Vec::new()
            }
            _ => vec![self.tags.event.clone()],
        };
        self.insert_formatted(buffer, iter, text, &base);
    }

    /// Inserts text with IRC formatting codes applied and links marked.
    fn insert_formatted(
        &mut self,
        buffer: &gtk::TextBuffer,
        iter: &mut gtk::TextIter,
        text: &str,
        base: &[gtk::TextTag],
    ) {
        let start = iter.offset();
        let mut plain = String::new();
        for span in format::parse(text) {
            let mut tags: Vec<gtk::TextTag> = base.to_vec();
            let style = span.style;
            for (on, tag) in [
                (style.bold, &self.tags.bold),
                (style.italic, &self.tags.italic),
                (style.underline, &self.tags.underline),
                (style.strikethrough, &self.tags.strikethrough),
                (style.monospace, &self.tags.monospace),
            ] {
                if on {
                    tags.push(tag.clone());
                }
            }
            let (foreground, background) = self.colors_for(style);
            if let Some(color) = foreground {
                tags.push(self.color_tag(false, color));
            }
            if let Some(color) = background {
                tags.push(self.color_tag(true, color));
            }
            let refs: Vec<&gtk::TextTag> = tags.iter().collect();
            buffer.insert_with_tags(iter, &span.text, &refs);
            plain.push_str(&span.text);
        }
        for range in format::find_urls(&plain) {
            let from = start + char_count(&plain[..range.start]);
            let to = start + char_count(&plain[..range.end]);
            buffer.apply_tag(
                &self.tags.link,
                &buffer.iter_at_offset(from),
                &buffer.iter_at_offset(to),
            );
        }
    }

    /// Colours for a span. A colour that would be unreadable on the
    /// background is dropped.
    fn colors_for(&self, style: Style) -> (Option<Color>, Option<Color>) {
        let theme = palette::theme(self.dark);
        let (mut foreground, mut background) = (style.foreground, style.background);
        if style.reverse {
            let default_foreground = palette::to_color(&theme.foreground);
            let default_background = palette::to_color(&theme.background);
            (foreground, background) = (
                Some(background.unwrap_or(default_background)),
                Some(foreground.unwrap_or(default_foreground)),
            );
        }
        let behind = background.unwrap_or_else(|| palette::to_color(&theme.background));
        if background.is_none() && foreground.is_some_and(|color| color.contrast(behind) < 1.6) {
            foreground = None;
        }
        (foreground, background)
    }

    fn color_tag(&mut self, background: bool, color: Color) -> gtk::TextTag {
        let name = format!("{}{}", if background { "bg" } else { "fg" }, color.to_hex());
        if let Some(tag) = self.colors.get(&name) {
            return tag.clone();
        }
        let rgba = palette::from_color(color);
        let tag = if background {
            gtk::TextTag::builder()
                .name(name.as_str())
                .background_rgba(&rgba)
                .build()
        } else {
            gtk::TextTag::builder()
                .name(name.as_str())
                .foreground_rgba(&rgba)
                .build()
        };
        self.table.add(&tag);
        self.colors.insert(name, tag.clone());
        tag
    }

    fn apply_theme(&self) {
        let theme = palette::theme(self.dark);
        for tag in [
            &self.tags.time,
            &self.tags.mark,
            &self.tags.event,
            &self.tags.day,
        ] {
            tag.set_foreground_rgba(Some(&theme.dim));
        }
        for (index, tag) in self.tags.nicks.iter().enumerate() {
            tag.set_foreground_rgba(Some(&palette::nick_color(index, self.dark)));
        }
        self.tags
            .own_nick
            .set_foreground_rgba(Some(&theme.own_nick));
        self.tags
            .assistant
            .set_foreground_rgba(Some(&theme.own_nick));
        self.tags.link.set_foreground_rgba(Some(&theme.link));
        self.tags.notice.set_foreground_rgba(Some(&theme.notice));
        self.tags.error.set_foreground_rgba(Some(&theme.error));
        self.tags
            .mention
            .set_paragraph_background_rgba(Some(&theme.mention));
    }

    /// Keeps the newest line in view until the user scrolls up to read, and
    /// again once they are back at the bottom.
    fn follow_new_lines(&self) {
        let adjustment = self.scroller.vadjustment();
        let follow = self.follow.clone();
        adjustment.connect_value_changed(move |adjustment| {
            if adjustment.value() >= adjustment.upper() - adjustment.page_size() - 2.0 {
                follow.set(true);
            }
        });
        // New text or a new window size: back to the bottom when following.
        // Deferred, because the view is still measuring when this fires.
        let follow = self.follow.clone();
        let view = self.view.clone();
        let pending = Rc::new(Cell::new(false));
        adjustment.connect_changed(move |_| {
            if follow.get() && !pending.replace(true) {
                let view = view.clone();
                let pending = pending.clone();
                glib::idle_add_local_once(move || {
                    pending.set(false);
                    scroll_to_end(&view);
                });
            }
        });

        // Only the user stops following: wheel or touchpad up, or grabbing the scroll bar.
        let scroll = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
        scroll.set_propagation_phase(gtk::PropagationPhase::Capture);
        let follow = self.follow.clone();
        let vertical = adjustment.clone();
        scroll.connect_scroll(move |_, _, dy| {
            if dy < 0.0 && vertical.value() > vertical.lower() {
                follow.set(false);
            }
            glib::Propagation::Proceed
        });
        self.scroller.add_controller(scroll);
        let grab = gtk::GestureClick::new();
        grab.set_propagation_phase(gtk::PropagationPhase::Capture);
        let follow = self.follow.clone();
        grab.connect_pressed(move |_, _, _, _| follow.set(false));
        self.scroller.vscrollbar().add_controller(grab);
    }

    /// Opens links on click and shows a hand cursor over them.
    fn open_links(&self) {
        let click = gtk::GestureClick::new();
        click.set_button(gdk::BUTTON_PRIMARY);
        let view = self.view.clone();
        let link = self.tags.link.clone();
        click.connect_released(move |_, presses, x, y| {
            let buffer = view.buffer();
            if presses != 1 || buffer.has_selection() {
                return;
            }
            let Some(uri) = link_at(&view, &link, x, y) else {
                return;
            };
            let window = view.root().and_downcast::<gtk::Window>();
            gtk::UriLauncher::new(&uri).launch(window.as_ref(), gio::Cancellable::NONE, |result| {
                if let Err(err) = result {
                    log::warn!("Could not open a link: {err}");
                }
            });
        });
        self.view.add_controller(click);

        let motion = gtk::EventControllerMotion::new();
        let view = self.view.clone();
        let link = self.tags.link.clone();
        motion.connect_motion(move |_, x, y| {
            let cursor = if link_at(&view, &link, x, y).is_some() {
                "pointer"
            } else {
                "text"
            };
            view.set_cursor_from_name(Some(cursor));
        });
        self.view.add_controller(motion);
    }
}

/// Scrolls to the newest line once the view has measured its text.
fn scroll_to_end(view: &gtk::TextView) {
    if let Some(mark) = view.buffer().mark(END_MARK) {
        view.scroll_to_mark(&mark, 0.0, true, 0.0, 1.0);
    }
}

/// The address of the link under the pointer, if any.
fn link_at(view: &gtk::TextView, link: &gtk::TextTag, x: f64, y: f64) -> Option<String> {
    let (x, y) = view.window_to_buffer_coords(gtk::TextWindowType::Widget, x as i32, y as i32);
    let iter = view.iter_at_location(x, y)?;
    if !iter.has_tag(link) {
        return None;
    }
    let mut start = iter;
    if !start.starts_tag(Some(link)) {
        start.backward_to_tag_toggle(Some(link));
    }
    let mut end = iter;
    end.forward_to_tag_toggle(Some(link));
    let text = view.buffer().text(&start, &end, false).to_string();
    if text.to_ascii_lowercase().starts_with("www.") {
        Some(format!("https://{text}"))
    } else {
        Some(text)
    }
}

/// Drops the oldest lines once a conversation grows past the limit, whole
/// blocks at a time.
fn trim(text: &mut Text) {
    let buffer = &text.buffer;
    let count = buffer.line_count();
    if count <= MAX_LINES + TRIM_BATCH {
        return;
    }
    let cut_line = count - MAX_LINES;
    let keep = text
        .blocks
        .partition_point(|block| buffer.iter_at_mark(&block.start).line() < cut_line);
    let Some(first_kept) = text.blocks.get(keep) else {
        return;
    };
    let mut start = buffer.start_iter();
    let mut cut = buffer.iter_at_mark(&first_kept.start);
    buffer.delete(&mut start, &mut cut);
    for block in text.blocks.drain(..keep) {
        buffer.delete_mark(&block.start);
    }
}

fn shorten(nick: &str) -> String {
    match nick.char_indices().nth(MAX_NICK_CHARS - 1) {
        Some((cut, _)) if nick.chars().count() > MAX_NICK_CHARS => format!("{}…", &nick[..cut]),
        _ => nick.to_string(),
    }
}

fn char_count(text: &str) -> i32 {
    i32::try_from(text.chars().count()).unwrap_or(i32::MAX)
}
