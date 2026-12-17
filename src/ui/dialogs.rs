//! Dialogs: adding or editing a network, preferences, confirmations and About.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use chat_app::config::{NetworkConfig, Preferences, is_websocket_address, parse_channel_list};
use chat_app::{APP_ID, APP_NAME, VERSION};
use gtk::pango;

/// The fields of the network dialog.
struct Form {
    name: adw::EntryRow,
    host: adw::EntryRow,
    port: adw::SpinRow,
    tls: adw::SwitchRow,
    accept_invalid_certs: adw::SwitchRow,
    server_password: adw::PasswordEntryRow,
    nickname: adw::EntryRow,
    username: adw::EntryRow,
    realname: adw::EntryRow,
    account: adw::EntryRow,
    account_password: adw::PasswordEntryRow,
    channels: adw::EntryRow,
    autoconnect: adw::SwitchRow,
}

impl Form {
    fn read(&self) -> NetworkConfig {
        NetworkConfig {
            name: self.name.text().trim().to_string(),
            host: self.host.text().trim().to_string(),
            port: self.port.value().round() as u16,
            tls: self.tls.is_active(),
            accept_invalid_certs: self.accept_invalid_certs.is_active(),
            nickname: self.nickname.text().trim().to_string(),
            username: self.username.text().trim().to_string(),
            realname: self.realname.text().trim().to_string(),
            server_password: self.server_password.text().to_string(),
            sasl_account: self.account.text().trim().to_string(),
            sasl_password: self.account_password.text().to_string(),
            channels: parse_channel_list(&self.channels.text()),
            autoconnect: self.autoconnect.is_active(),
        }
    }
}

/// Asks for a network's settings. `existing` fills in the form for editing.
pub fn network(
    parent: &impl IsA<gtk::Widget>,
    existing: Option<&NetworkConfig>,
    default_nick: &str,
    on_save: impl Fn(NetworkConfig) + 'static,
) {
    let editing = existing.is_some();
    let config = existing.cloned().unwrap_or_else(|| NetworkConfig {
        nickname: default_nick.to_string(),
        ..NetworkConfig::default()
    });

    let port = adw::SpinRow::with_range(1.0, 65535.0, 1.0);
    port.set_title("Port");
    port.set_value(f64::from(config.port));
    let form = Rc::new(Form {
        name: entry_row("Name (optional)", &config.name),
        host: entry_row("Server address", &config.host),
        port,
        tls: switch_row(
            "Use encryption (TLS)",
            "Recommended. Encrypted connections usually use port 6697.",
            config.tls,
        ),
        accept_invalid_certs: switch_row(
            "Accept invalid certificates",
            "Only for servers with self-signed certificates",
            config.accept_invalid_certs,
        ),
        server_password: password_row("Server password (optional)", &config.server_password),
        nickname: entry_row("Nickname", &config.nickname),
        username: entry_row("Username (optional)", &config.username),
        realname: entry_row("Real name (optional)", &config.realname),
        account: entry_row("Account name", &config.sasl_account),
        account_password: password_row("Account password", &config.sasl_password),
        channels: entry_row("Channels", &config.channels.join(", ")),
        autoconnect: switch_row("Connect at startup", "", config.autoconnect),
    });
    // A WebSocket address (wss://…) sets the port and encryption itself.
    let update_rows = {
        let form = form.clone();
        move || {
            let host = form.host.text();
            let websocket = is_websocket_address(&host);
            let encrypted = if websocket {
                host.trim().to_ascii_lowercase().starts_with("wss://")
            } else {
                form.tls.is_active()
            };
            form.port.set_sensitive(!websocket);
            form.tls.set_sensitive(!websocket);
            form.accept_invalid_certs.set_sensitive(encrypted);
        }
    };
    update_rows();
    {
        let update_rows = update_rows.clone();
        form.host.connect_changed(move |_| update_rows());
    }
    form.tls.connect_active_notify(move |_| update_rows());
    // Switching encryption also switches the usual port, unless it was changed.
    {
        let port = form.port.clone();
        form.tls.connect_active_notify(move |row| {
            let current = port.value().round() as u16;
            if row.is_active() && current == 6667 {
                port.set_value(6697.0);
            } else if !row.is_active() && current == 6697 {
                port.set_value(6667.0);
            }
        });
    }

    let page = adw::PreferencesPage::new();
    page.add(&group(
        "Server",
        Some("A server name like irc.libera.chat, or for servers you reach over WebSocket, a full address like wss://example.org/irc"),
        &[
            form.host.upcast_ref(),
            form.port.upcast_ref(),
            form.tls.upcast_ref(),
            form.accept_invalid_certs.upcast_ref(),
            form.server_password.upcast_ref(),
            form.name.upcast_ref(),
        ],
    ));
    page.add(&group(
        "You",
        None,
        &[
            form.nickname.upcast_ref(),
            form.username.upcast_ref(),
            form.realname.upcast_ref(),
        ],
    ));
    page.add(&group(
        "Account",
        Some("Chat App logs in to this account when it connects: your registered nickname, or your account on a private network with its access key as the password. Leave these empty otherwise."),
        &[form.account.upcast_ref(), form.account_password.upcast_ref()],
    ));
    page.add(&group(
        "Channels",
        Some("Separate channels with commas. For a channel with a key, add the key after its name: #private secret"),
        &[form.channels.upcast_ref(), form.autoconnect.upcast_ref()],
    ));

    let title = adw::WindowTitle::new(
        if editing {
            "Edit Network"
        } else {
            "Add Network"
        },
        "",
    );
    let cancel = gtk::Button::with_mnemonic("_Cancel");
    let save = gtk::Button::builder()
        .label(if editing { "_Save" } else { "_Add" })
        .use_underline(true)
        .css_classes(["suggested-action"])
        .build();
    let header = adw::HeaderBar::builder()
        .show_start_title_buttons(false)
        .show_end_title_buttons(false)
        .title_widget(&title)
        .build();
    header.pack_start(&cancel);
    header.pack_end(&save);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&header);
    toolbar.set_content(Some(&page));
    let dialog = adw::Dialog::builder()
        .title(title.title().as_str())
        .content_width(520)
        .content_height(720)
        .child(&toolbar)
        .build();

    // The save button works only for usable settings; the header says what is missing.
    let validate: Rc<dyn Fn()> = {
        let form = form.clone();
        let save = save.clone();
        let title = title.clone();
        Rc::new(move || {
            let problem = form.read().problem();
            save.set_sensitive(problem.is_none());
            title.set_subtitle(problem.unwrap_or_default());
        })
    };
    validate();
    for row in [&form.host, &form.nickname] {
        let validate = validate.clone();
        row.connect_changed(move |_| validate());
    }
    {
        let validate = validate.clone();
        form.port.connect_value_notify(move |_| validate());
    }

    {
        let dialog = dialog.clone();
        cancel.connect_clicked(move |_| {
            dialog.close();
        });
    }
    {
        let dialog = dialog.clone();
        let form = form.clone();
        save.connect_clicked(move |_| {
            let config = form.read();
            if config.problem().is_none() {
                on_save(config);
                dialog.close();
            }
        });
    }
    dialog.present(Some(parent));
    if !editing {
        form.host.grab_focus();
    }
}

/// The login a server asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Login {
    /// An account name and its password: on a private network, the access
    /// key.
    Account { name: String, password: String },
    /// The server password.
    ServerPassword(String),
}

impl Login {
    fn is_complete(&self) -> bool {
        match self {
            Self::Account { name, password } => !name.is_empty() && !password.is_empty(),
            Self::ServerPassword(password) => !password.is_empty(),
        }
    }
}

/// Asks for the login a server turned away, starting from `current`.
pub fn log_in(
    parent: &impl IsA<gtk::Widget>,
    network: &str,
    current: Login,
    on_log_in: impl Fn(Login) + 'static,
) {
    let account = matches!(current, Login::Account { .. });
    let (name_text, password_text, description) = match &current {
        Login::Account { name, password } => (
            name.as_str(),
            password.as_str(),
            "Chat App logs in to this account whenever it connects. On a private network, \
             the password is the access key you were given.",
        ),
        Login::ServerPassword(password) => (
            "",
            password.as_str(),
            "The password this server asks for when Chat App connects.",
        ),
    };
    let name = entry_row("Account name", name_text);
    let password = password_row(
        if account {
            "Password or access key"
        } else {
            "Server password"
        },
        password_text,
    );
    let rows: Vec<&gtk::Widget> = if account {
        vec![name.upcast_ref(), password.upcast_ref()]
    } else {
        vec![password.upcast_ref()]
    };
    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .margin_top(12)
        .margin_bottom(24)
        .margin_start(18)
        .margin_end(18)
        .build();
    content.append(&group("", Some(description), &rows));

    let title = adw::WindowTitle::new("Log In", network);
    let cancel = gtk::Button::with_mnemonic("_Cancel");
    let submit = gtk::Button::builder()
        .label("_Log In")
        .use_underline(true)
        .css_classes(["suggested-action"])
        .build();
    let header = adw::HeaderBar::builder()
        .show_start_title_buttons(false)
        .show_end_title_buttons(false)
        .title_widget(&title)
        .build();
    header.pack_start(&cancel);
    header.pack_end(&submit);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&header);
    toolbar.set_content(Some(&content));
    let dialog = adw::Dialog::builder()
        .title("Log In")
        .content_width(440)
        .child(&toolbar)
        .build();

    let read: Rc<dyn Fn() -> Login> = {
        let (name, password) = (name.clone(), password.clone());
        Rc::new(move || {
            if account {
                Login::Account {
                    name: name.text().trim().to_string(),
                    password: password.text().to_string(),
                }
            } else {
                Login::ServerPassword(password.text().to_string())
            }
        })
    };
    let validate = {
        let (read, submit) = (read.clone(), submit.clone());
        move || submit.set_sensitive(read().is_complete())
    };
    validate();
    for row in [name.upcast_ref::<adw::EntryRow>(), password.upcast_ref()] {
        let validate = validate.clone();
        row.connect_changed(move |_| validate());
    }
    let finish: Rc<dyn Fn()> = {
        let dialog = dialog.clone();
        Rc::new(move || {
            let login = read();
            if login.is_complete() {
                on_log_in(login);
                dialog.close();
            }
        })
    };
    {
        let finish = finish.clone();
        submit.connect_clicked(move |_| finish());
    }
    // Enter in the last field logs in; in the account name it moves on.
    {
        let finish = finish.clone();
        password.connect_entry_activated(move |_| finish());
    }
    {
        let password = password.clone();
        name.connect_entry_activated(move |_| {
            password.grab_focus();
        });
    }
    {
        let dialog = dialog.clone();
        cancel.connect_clicked(move |_| {
            dialog.close();
        });
    }
    dialog.present(Some(parent));
    if account && name.text().trim().is_empty() {
        name.grab_focus();
    } else {
        password.grab_focus();
    }
}

/// The preferences window. Every change is applied at once through `on_change`.
pub fn preferences(
    parent: &impl IsA<gtk::Widget>,
    current: &Preferences,
    current_font: Option<pango::FontDescription>,
    on_change: impl Fn(Preferences) + 'static,
    test_cloud: impl Fn(String, String, Box<dyn FnOnce(Result<String, String>)>) + 'static,
) {
    let state = Rc::new(RefCell::new(current.clone()));
    let changed: Rc<dyn Fn()> = {
        let state = state.clone();
        Rc::new(move || on_change(state.borrow().clone()))
    };

    let timestamps = switch_row("Show timestamps", "", current.show_timestamps);
    let joins = switch_row("Show joins, parts and quits", "", current.show_joins_parts);
    let notifications = switch_row(
        "Notify about mentions and private messages",
        "When the window is in the background or another conversation is open",
        current.notifications,
    );
    for (row, setting) in [
        (
            &timestamps,
            (|p: &mut Preferences, on| p.show_timestamps = on) as fn(&mut Preferences, bool),
        ),
        (&joins, |p, on| p.show_joins_parts = on),
        (&notifications, |p, on| p.notifications = on),
    ] {
        let state = state.clone();
        let changed = changed.clone();
        row.connect_active_notify(move |row| {
            setting(&mut state.borrow_mut(), row.is_active());
            changed();
        });
    }

    let font_button = gtk::FontDialogButton::builder()
        .dialog(&gtk::FontDialog::builder().title("Message Font").build())
        .valign(gtk::Align::Center)
        .use_font(true)
        .build();
    let system_font = || {
        gtk::Settings::default()
            .and_then(|settings| settings.gtk_font_name())
            .map(|name| pango::FontDescription::from_string(&name))
    };
    let shown_font = if current.font.is_empty() {
        current_font.or_else(system_font)
    } else {
        Some(pango::FontDescription::from_string(&current.font))
    };
    if let Some(font) = shown_font {
        font_button.set_font_desc(&font);
    }
    // Showing the default font again after a reset is not a font choice.
    let resetting = Rc::new(Cell::new(false));
    {
        let state = state.clone();
        let changed = changed.clone();
        let resetting = resetting.clone();
        font_button.connect_font_desc_notify(move |button| {
            if resetting.get() {
                return;
            }
            state.borrow_mut().font = button
                .font_desc()
                .map(|font| font.to_string())
                .unwrap_or_default();
            changed();
        });
    }
    let reset = gtk::Button::builder()
        .icon_name("edit-undo-symbolic")
        .tooltip_text("Use the system font")
        .valign(gtk::Align::Center)
        .css_classes(["flat"])
        .build();
    {
        let font_button = font_button.clone();
        let (state, changed) = (state.clone(), changed.clone());
        reset.connect_clicked(move |_| {
            state.borrow_mut().font.clear();
            changed();
            if let Some(font) = system_font() {
                resetting.set(true);
                font_button.set_font_desc(&font);
                resetting.set(false);
            }
        });
    }
    let font_row = adw::ActionRow::builder().title("Message font").build();
    font_row.add_suffix(&reset);
    font_row.add_suffix(&font_button);

    let page = adw::PreferencesPage::builder()
        .title("General")
        .icon_name("preferences-system-symbolic")
        .build();
    page.add(&group(
        "Messages",
        None,
        &[
            timestamps.upcast_ref(),
            joins.upcast_ref(),
            font_row.upcast_ref(),
        ],
    ));
    page.add(&group("Notifications", None, &[notifications.upcast_ref()]));
    page.add(&cloud_group(current, &state, &changed, test_cloud));
    let dialog = adw::PreferencesDialog::builder()
        .title("Preferences")
        .search_enabled(false)
        .build();
    dialog.add(&page);
    dialog.present(Some(parent));
}

/// Settings for the cloud features: catch-up summaries, translation, the
/// assistant and link previews.
fn cloud_group(
    current: &Preferences,
    state: &Rc<RefCell<Preferences>>,
    changed: &Rc<dyn Fn()>,
    test_cloud: impl Fn(String, String, Box<dyn FnOnce(Result<String, String>)>) + 'static,
) -> adw::PreferencesGroup {
    let address = adw::EntryRow::builder()
        .title("Service address")
        .text(&current.cloud_url)
        .show_apply_button(true)
        .build();
    let token = adw::PasswordEntryRow::builder()
        .title("Device token")
        .text(&current.cloud_token)
        .show_apply_button(true)
        .build();
    let language = adw::EntryRow::builder()
        .title("Your language, for summaries and translations")
        .text(&current.language)
        .show_apply_button(true)
        .build();
    let previews = switch_row(
        "Show link previews",
        "The cloud service fetches the page, so sites don't see your address",
        current.link_previews,
    );
    let check = adw::ActionRow::builder()
        .title("Connection")
        .subtitle("Not checked yet")
        .build();
    let test_button = gtk::Button::builder()
        .label("Test")
        .valign(gtk::Align::Center)
        .build();
    check.add_suffix(&test_button);

    {
        let (state, changed) = (state.clone(), changed.clone());
        address.connect_apply(move |row| {
            state.borrow_mut().cloud_url = row.text().trim().to_string();
            changed();
        });
    }
    {
        let (state, changed) = (state.clone(), changed.clone());
        token.connect_apply(move |row| {
            state.borrow_mut().cloud_token = row.text().trim().to_string();
            changed();
        });
    }
    {
        let (state, changed) = (state.clone(), changed.clone());
        language.connect_apply(move |row| {
            let text = row.text().trim().to_string();
            state.borrow_mut().language = if text.is_empty() {
                "English".to_string()
            } else {
                text
            };
            changed();
        });
    }
    {
        let (state, changed) = (state.clone(), changed.clone());
        previews.connect_active_notify(move |row| {
            state.borrow_mut().link_previews = row.is_active();
            changed();
        });
    }
    {
        let (address, token, check) = (address.clone(), token.clone(), check.clone());
        test_button.connect_clicked(move |button| {
            button.set_sensitive(false);
            check.set_subtitle("Checking…");
            let (check, button) = (check.clone(), button.clone());
            test_cloud(
                address.text().trim().to_string(),
                token.text().trim().to_string(),
                Box::new(move |result| {
                    button.set_sensitive(true);
                    match result {
                        Ok(device) => check.set_subtitle(&format!("Connected as {device}")),
                        Err(problem) => check.set_subtitle(&problem),
                    }
                }),
            );
        });
    }

    group(
        "Cloud",
        Some(
            "Catch-up summaries, translation, the assistant and link previews. Press ✓ after changing a field.",
        ),
        &[
            address.upcast_ref(),
            token.upcast_ref(),
            language.upcast_ref(),
            previews.upcast_ref(),
            check.upcast_ref(),
        ],
    )
}

/// Asks before removing a network.
pub fn confirm_remove(parent: &impl IsA<gtk::Widget>, name: &str, on_confirm: impl Fn() + 'static) {
    let dialog = adw::AlertDialog::new(
        Some(&format!("Remove {name}?")),
        Some("Chat App disconnects from this network and forgets its settings."),
    );
    dialog.add_responses(&[("cancel", "_Cancel"), ("remove", "_Remove")]);
    dialog.set_response_appearance("remove", adw::ResponseAppearance::Destructive);
    dialog.set_default_response(Some("cancel"));
    dialog.set_close_response("cancel");
    dialog.connect_response(None, move |_, response| {
        if response == "remove" {
            on_confirm();
        }
    });
    dialog.present(Some(parent));
}

pub fn about(parent: &impl IsA<gtk::Widget>) {
    let dialog = adw::AboutDialog::builder()
        .application_name(APP_NAME)
        .application_icon(APP_ID)
        .version(VERSION)
        .developer_name("Bob Vasic")
        .comments("A desktop IRC client for Linux, Mac and Windows.")
        .website("https://github.com/bobvasic/chat-app")
        .issue_url("https://github.com/bobvasic/chat-app/issues")
        .build();
    dialog.present(Some(parent));
}

fn group(title: &str, description: Option<&str>, rows: &[&gtk::Widget]) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder().title(title).build();
    if let Some(description) = description {
        group.set_description(Some(description));
    }
    for row in rows {
        group.add(*row);
    }
    group
}

fn entry_row(title: &str, text: &str) -> adw::EntryRow {
    adw::EntryRow::builder().title(title).text(text).build()
}

fn password_row(title: &str, text: &str) -> adw::PasswordEntryRow {
    adw::PasswordEntryRow::builder()
        .title(title)
        .text(text)
        .build()
}

fn switch_row(title: &str, subtitle: &str, active: bool) -> adw::SwitchRow {
    let row = adw::SwitchRow::builder()
        .title(title)
        .active(active)
        .build();
    if !subtitle.is_empty() {
        row.set_subtitle(subtitle);
    }
    row
}
