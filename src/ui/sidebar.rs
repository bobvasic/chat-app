//! The list of networks and their conversations.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use adw::prelude::*;
use chat_app::NetworkId;
use chat_app::model::{Buffer, BufferId, BufferKind, Network, State, Status};
use gtk::{gdk, gio, graphene, pango};

struct Row {
    row: gtk::ListBoxRow,
    label: gtk::Label,
    badge: gtk::Label,
    status: Option<gtk::Label>,
}

pub struct Sidebar {
    /// The sidebar's content: the list, scrolling.
    pub widget: gtk::Box,
    pub list: gtk::ListBox,
    /// The menu a row opens with a right-click, a long press or the Menu key.
    menu: gtk::PopoverMenu,
    /// Where keyboard focus was when the menu opened, to return it there.
    focus_before_menu: Rc<RefCell<Option<gtk::Widget>>>,
    rows: HashMap<BufferId, Row>,
    order: Vec<BufferId>,
}

impl Sidebar {
    pub fn new() -> Self {
        let list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::Single)
            .css_classes(["navigation-sidebar"])
            .build();
        let scroller = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .child(&list)
            .build();
        let widget = gtk::Box::new(gtk::Orientation::Vertical, 0);
        widget.append(&scroller);
        // The menu belongs to the box, which sizes and places it as it
        // changes; the list itself would leave it cut short.
        let menu = gtk::PopoverMenu::from_model(None::<&gio::MenuModel>);
        menu.set_has_arrow(false);
        menu.set_halign(gtk::Align::Start);
        menu.set_parent(&widget);
        let focus_before_menu: Rc<RefCell<Option<gtk::Widget>>> = Rc::default();
        {
            let focus_before_menu = focus_before_menu.clone();
            menu.connect_closed(move |_| {
                let Some(widget) = focus_before_menu.take() else {
                    return;
                };
                // The menu closes before its chosen item runs, so a dialog
                // the item opens takes the focus from here and gives it back
                // here when it closes. Never take it from an open dialog.
                let dialog_open = widget
                    .root()
                    .and_downcast::<adw::ApplicationWindow>()
                    .is_some_and(|window| window.visible_dialog().is_some());
                if !dialog_open && widget.is_mapped() {
                    widget.grab_focus();
                }
            });
        }
        Self {
            widget,
            list,
            menu,
            focus_before_menu,
            rows: HashMap::new(),
            order: Vec::new(),
        }
    }

    /// The conversation whose row is at this height in the list.
    pub fn id_at_y(&self, y: f64) -> Option<BufferId> {
        let row = self.list.row_at_y(y as i32)?;
        self.id_at(row.index())
    }

    /// The conversation whose row has keyboard focus, and where the row is.
    pub fn focused(&self) -> Option<(BufferId, gdk::Rectangle)> {
        let row = self.list.focus_child().and_downcast::<gtk::ListBoxRow>()?;
        let id = self.id_at(row.index())?;
        let bounds = row.compute_bounds(&self.list)?;
        let area = gdk::Rectangle::new(
            bounds.x() as i32,
            bounds.y() as i32,
            bounds.width() as i32,
            bounds.height() as i32,
        );
        Some((id, area))
    }

    /// Shows `model` as a menu pointing at `area`, in list coordinates.
    pub fn open_menu(&self, model: &gio::Menu, area: &gdk::Rectangle) {
        let origin = graphene::Point::new(area.x() as f32, area.y() as f32);
        let Some(origin) = self.list.compute_point(&self.widget, &origin) else {
            return;
        };
        let area = gdk::Rectangle::new(
            origin.x() as i32,
            origin.y() as i32,
            area.width(),
            area.height(),
        );
        let focus = self.list.root().and_then(|root| root.focus());
        self.focus_before_menu.replace(focus);
        self.menu.set_menu_model(Some(model));
        self.menu.set_pointing_to(Some(&area));
        self.menu.popup();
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
            self.refresh_row(&state.network_label(network), network, buffer);
        }
    }

    pub fn refresh_network(&self, state: &State, id: NetworkId) {
        if let Some(network) = state.network(id) {
            let label = state.network_label(network);
            for buffer in network.buffers() {
                self.refresh_row(&label, network, buffer);
            }
        }
    }

    /// `label` is how the network is named, for its server row.
    fn refresh_row(&self, label: &str, network: &Network, buffer: &Buffer) {
        let Some(row) = self.rows.get(&buffer.id) else {
            return;
        };
        let name = match buffer.kind {
            BufferKind::Server => label,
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
                status if status.is_stopped() => "offline",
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

impl Drop for Sidebar {
    fn drop(&mut self) {
        self.menu.unparent();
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
