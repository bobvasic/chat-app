//! The list of networks and their conversations.

use std::collections::HashMap;

use chat_app::model::{Buffer, BufferId, BufferKind, Network, State, Status};
use gtk::pango;
use gtk::prelude::*;

struct Row {
    row: gtk::ListBoxRow,
    label: gtk::Label,
    badge: gtk::Label,
    status: Option<gtk::Label>,
}

pub struct Sidebar {
    pub list: gtk::ListBox,
    rows: HashMap<BufferId, Row>,
    order: Vec<BufferId>,
}

impl Sidebar {
    pub fn new() -> Self {
        let list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::Single)
            .css_classes(["navigation-sidebar"])
            .build();
        Self {
            list,
            rows: HashMap::new(),
            order: Vec::new(),
        }
    }

    /// Brings the rows in line with the conversations: new rows are inserted
    /// and gone ones removed, while the others stay. Recreating every row
    /// would move keyboard focus, and the list then selects rows on its own.
    pub fn sync(&mut self, state: &State, selected: Option<BufferId>) {
        let wanted: Vec<BufferId> = state
            .networks()
            .iter()
            .flat_map(|network| ordered(network).into_iter().map(|buffer| buffer.id))
            .collect();

        self.order.retain(|id| {
            let keep = wanted.contains(id);
            if !keep && let Some(row) = self.rows.remove(id) {
                self.list.remove(&row.row);
            }
            keep
        });

        for (index, id) in wanted.iter().enumerate() {
            if self.order.get(index) == Some(id) {
                continue;
            }
            let position = i32::try_from(index).unwrap_or(-1);
            if let Some(old) = self.order.iter().position(|known| known == id) {
                // Moved, for example a renamed private conversation.
                self.order.remove(old);
                if let Some(row) = self.rows.get(id) {
                    self.list.remove(&row.row);
                    self.list.insert(&row.row, position);
                }
            } else if let Some((_, buffer)) = state.buffer(*id) {
                let row = Row::new(buffer.kind);
                self.list.insert(&row.row, position);
                self.rows.insert(*id, row);
            }
            self.order.insert(index, *id);
        }

        for id in &wanted {
            self.refresh(state, *id);
        }
        self.select(selected);
    }

    pub fn refresh(&self, state: &State, id: BufferId) {
        if let Some((network, buffer)) = state.buffer(id) {
            self.refresh_row(network, buffer);
        }
    }

    pub fn refresh_network(&self, network: &Network) {
        for buffer in network.buffers() {
            self.refresh_row(network, buffer);
        }
    }

    fn refresh_row(&self, network: &Network, buffer: &Buffer) {
        let Some(row) = self.rows.get(&buffer.id) else {
            return;
        };
        let name = match buffer.kind {
            BufferKind::Server => network.name.as_str(),
            _ => buffer.name.as_str(),
        };
        row.label.set_text(name);

        // Unread messages, coloured when one of them mentions you.
        let count = buffer.unread.max(buffer.highlights);
        row.badge.set_visible(count > 0);
        row.badge.set_text(&if count > 99 {
            "99+".to_string()
        } else {
            count.to_string()
        });
        set_class(&row.badge, "mention", buffer.highlights > 0);
        set_class(&row.label, "unread", count > 0);

        let online = network.status == Status::Connected;
        let inactive = !online || (buffer.kind == BufferKind::Channel && !buffer.joined);
        set_class(&row.label, "dim-label", inactive);

        if let Some(status) = &row.status {
            let class = match network.status {
                Status::Connected => "online",
                Status::Disconnected => "offline",
                _ => "connecting",
            };
            for known in ["online", "connecting", "offline"] {
                set_class(status, known, known == class);
            }
            row.row.set_tooltip_text(Some(&network.status.describe()));
        }
    }

    pub fn select(&self, id: Option<BufferId>) {
        match id.and_then(|id| self.rows.get(&id)) {
            Some(row) => self.list.select_row(Some(&row.row)),
            None => self.list.unselect_all(),
        }
    }

    /// The conversation shown in row `index`.
    pub fn id_at(&self, index: i32) -> Option<BufferId> {
        usize::try_from(index)
            .ok()
            .and_then(|index| self.order.get(index))
            .copied()
    }

    /// The conversation `step` rows away from `id`, wrapping around.
    pub fn neighbor(&self, id: BufferId, step: isize) -> Option<BufferId> {
        let position = self.order.iter().position(|known| *known == id)?;
        let count = self.order.len() as isize;
        let next = (position as isize + step).rem_euclid(count);
        self.order.get(next as usize).copied()
    }
}

impl Row {
    fn new(kind: BufferKind) -> Self {
        let label = gtk::Label::builder()
            .xalign(0.0)
            .hexpand(true)
            .ellipsize(pango::EllipsizeMode::End)
            .css_classes(["buffer-name"])
            .build();
        let badge = gtk::Label::builder()
            .valign(gtk::Align::Center)
            .visible(false)
            .css_classes(["unread-badge"])
            .build();
        let content = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let mut status = None;
        match kind {
            BufferKind::Server => {
                label.add_css_class("heading");
                status = Some(
                    gtk::Label::builder()
                        .label("●")
                        .valign(gtk::Align::Center)
                        .css_classes(["status-dot"])
                        .build(),
                );
            }
            BufferKind::Channel => content.set_margin_start(10),
            BufferKind::Query => {
                content.set_margin_start(10);
                content.append(&gtk::Image::from_icon_name("avatar-default-symbolic"));
            }
        }
        content.append(&label);
        if let Some(status) = &status {
            content.append(status);
        }
        content.append(&badge);
        let row = gtk::ListBoxRow::builder().child(&content).build();
        Self {
            row,
            label,
            badge,
            status,
        }
    }
}

/// Server first, then channels, then private conversations, each by name.
fn ordered(network: &Network) -> Vec<&Buffer> {
    let casemapping = network.casemapping();
    let mut buffers: Vec<&Buffer> = network.buffers().iter().collect();
    buffers.sort_by_cached_key(|buffer| {
        let group = match buffer.kind {
            BufferKind::Server => 0,
            BufferKind::Channel => 1,
            BufferKind::Query => 2,
        };
        (group, casemapping.fold(&buffer.name))
    });
    buffers
}

fn set_class(widget: &impl IsA<gtk::Widget>, class: &str, on: bool) {
    if on {
        widget.add_css_class(class);
    } else {
        widget.remove_css_class(class);
    }
}
