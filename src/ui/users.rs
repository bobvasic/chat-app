//! The member list of the current channel.

use std::cell::Cell;
use std::rc::Rc;

use chat_app::model::User;
use gtk::prelude::*;
use gtk::{glib, pango};

use super::palette;

/// Separates the fields of a list entry; it cannot occur in nicknames.
const SEPARATOR: char = '\u{1f}';

pub struct UserList {
    pub widget: gtk::Box,
    pub view: gtk::ListView,
    count: gtk::Label,
    model: gtk::StringList,
    dark: Rc<Cell<bool>>,
}

impl UserList {
    pub fn new() -> Self {
        let model = gtk::StringList::new(&[]);
        let dark = Rc::new(Cell::new(false));
        let factory = gtk::SignalListItemFactory::new();
        factory.connect_setup(|_, item| {
            let Some(item) = item.downcast_ref::<gtk::ListItem>() else {
                return;
            };
            let label = gtk::Label::builder()
                .xalign(0.0)
                .ellipsize(pango::EllipsizeMode::End)
                .build();
            item.set_child(Some(&label));
        });
        let theme = dark.clone();
        factory.connect_bind(move |_, item| {
            let Some(item) = item.downcast_ref::<gtk::ListItem>() else {
                return;
            };
            let (Some(label), Some(entry)) = (
                item.child().and_downcast::<gtk::Label>(),
                item.item().and_downcast::<gtk::StringObject>(),
            ) else {
                return;
            };
            let raw = entry.string();
            let (prefix, nick, away) = decode(&raw);
            let color = palette::css_hex(&palette::for_nick(nick, theme.get()));
            label.set_markup(&format!(
                "<span alpha=\"{alpha}\"><b>{prefix}</b><span foreground=\"{color}\">{nick}</span></span>",
                alpha = if away { "45%" } else { "100%" },
                prefix = glib::markup_escape_text(prefix),
                nick = glib::markup_escape_text(nick),
            ));
            label.set_tooltip_text(away.then_some("Away"));
        });

        let view = gtk::ListView::builder()
            .model(&gtk::NoSelection::new(Some(model.clone())))
            .factory(&factory)
            .css_classes(["navigation-sidebar", "user-list"])
            .build();
        let scroller = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .child(&view)
            .build();
        let count = gtk::Label::builder()
            .xalign(0.0)
            .css_classes(["caption-heading", "dim-label", "user-count"])
            .build();
        let widget = gtk::Box::new(gtk::Orientation::Vertical, 0);
        widget.append(&count);
        widget.append(&scroller);
        Self {
            widget,
            view,
            count,
            model,
            dark,
        }
    }

    pub fn set_users(&self, users: &[&User], dark: bool) {
        self.dark.set(dark);
        let entries: Vec<String> = users.iter().map(|user| encode(user)).collect();
        let refs: Vec<&str> = entries.iter().map(String::as_str).collect();
        self.model.splice(0, self.model.n_items(), &refs);
        self.count.set_text(&match users.len() {
            1 => "1 user".to_string(),
            count => format!("{count} users"),
        });
    }

    /// The nickname in row `position`.
    pub fn nick_at(&self, position: u32) -> Option<String> {
        self.model
            .string(position)
            .map(|raw| decode(&raw).1.to_string())
    }
}

fn encode(user: &User) -> String {
    let prefix: String = user.prefixes.chars().take(1).collect();
    format!(
        "{prefix}{SEPARATOR}{}{SEPARATOR}{}",
        user.nick,
        u8::from(user.away)
    )
}

fn decode(raw: &str) -> (&str, &str, bool) {
    let mut fields = raw.splitn(3, SEPARATOR);
    let prefix = fields.next().unwrap_or_default();
    let nick = fields.next().unwrap_or_default();
    let away = fields.next() == Some("1");
    (prefix, nick, away)
}
