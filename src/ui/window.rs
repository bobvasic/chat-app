//! The main window, and the controller that ties together the model, the
//! network connections and the widgets.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::time::Duration;

use adw::prelude::*;
use chat_app::cloud::{CloudClient, CloudLine};
use chat_app::config::{Config, NetworkConfig, Preferences, network_address};
use chat_app::input::{self, Action, Context, SayKind};
use chat_app::irc::{Message, ctcp, format};
use chat_app::model::{self, BufferId, BufferKind, Change, LineKind, State, Status};
use chat_app::net::{self, ChannelJoin, ConnectionConfig, NetEvent, ReconnectPolicy, Refusal};
use chat_app::{APP_ID, APP_NAME, NetworkId};
use gtk::glib::translate::IntoGlib;
use gtk::{gdk, gio, glib, pango};
use tokio::sync::mpsc;

use super::chat::ChatView;
use super::dialogs;
use super::sidebar::Sidebar;
use super::users::UserList;

const NOT_CONNECTED: &str = "Not connected. Use Connect in the menu, or type /connect.";
const SAVE_DELAY: Duration = Duration::from_secs(2);
const HISTORY: usize = 200;
const CLOUD_OFF: &str =
    "Cloud features are off. Add the service address and your device token in Preferences.";
/// Link previews requested at once, at most.
const MAX_PENDING_PREVIEWS: usize = 4;
/// Where the Chat App network's newcomers meet.
const LOBBY: &str = "#chat-app";
/// Messages given as context to the assistant.
const ASK_CONTEXT_LINES: usize = 30;

type Shared = Rc<RefCell<App>>;
type WeakApp = Weak<RefCell<App>>;
type Events = mpsc::UnboundedSender<(NetworkId, NetEvent)>;

/// Runs `f` on the app unless it is gone or busy. The app is busy when the
/// signal comes from one of its own widget changes, which it already handles.
fn with_app<R>(weak: &WeakApp, fallback: R, f: impl FnOnce(&mut App) -> R) -> R {
    let Some(shared) = weak.upgrade() else {
        return fallback;
    };
    let Ok(mut app) = shared.try_borrow_mut() else {
        return fallback;
    };
    f(&mut app)
}

/// Opens the main window, or brings it to the front when it is already open.
pub fn activate(application: &adw::Application, runtime: &tokio::runtime::Handle) {
    if let Some(window) = application.active_window() {
        window.present();
        return;
    }
    let config_path = glib::user_config_dir().join("chat-app").join("config.toml");
    let (config, load_problem) = load_config(&config_path);
    let (events, mut receiver) = mpsc::unbounded_channel();
    let shared = App::new(application, runtime.clone(), events, config, config_path);

    // Network events arrive here, on the main thread, in batches.
    let weak = Rc::downgrade(&shared);
    glib::spawn_future_local(async move {
        while let Some((id, event)) = receiver.recv().await {
            let Some(shared) = weak.upgrade() else {
                break;
            };
            let mut app = shared.borrow_mut();
            app.on_net_event(id, event);
            while let Ok((id, event)) = receiver.try_recv() {
                app.on_net_event(id, event);
            }
            app.update_actions();
        }
    });

    let window = shared.borrow().w.window.clone();
    shared.borrow_mut().start(load_problem);
    window.present();
}

/// Reads the settings. A file that can't be read is moved aside, so saving
/// later cannot overwrite what the user wrote.
fn load_config(path: &std::path::Path) -> (Config, Option<String>) {
    match Config::load(path) {
        Ok(config) => (config, None),
        Err(err) => {
            let backup = path.with_extension("toml.invalid");
            let moved = std::fs::rename(path, &backup).is_ok();
            log::error!("Could not read {}: {err}", path.display());
            let problem = if moved {
                format!(
                    "Your settings could not be read and were moved to {}",
                    backup.display()
                )
            } else {
                format!("Your settings could not be read: {err}")
            };
            (Config::default(), Some(problem))
        }
    }
}

struct NetworkEntry {
    id: NetworkId,
    config: NetworkConfig,
    handle: Option<net::Handle>,
    task: Option<tokio::task::JoinHandle<()>>,
}

impl NetworkEntry {
    fn running(&self) -> bool {
        self.handle
            .as_ref()
            .is_some_and(|handle| !handle.is_closed())
    }
}

/// Tab completion in progress: pressing Tab again picks the next candidate.
struct Completion {
    start: usize,
    end: usize,
    original: String,
    candidates: Vec<String>,
    index: usize,
    result: String,
}

struct Widgets {
    window: adw::ApplicationWindow,
    toasts: adw::ToastOverlay,
    split: adw::NavigationSplitView,
    content_page: adw::NavigationPage,
    stack: gtk::Stack,
    title: adw::WindowTitle,
    /// Offers to fix the login when a server turned it away.
    banner: adw::Banner,
    users_split: adw::OverlaySplitView,
    users_button: gtk::ToggleButton,
    menu_button: gtk::MenuButton,
    entry: gtk::Entry,
    nick_button: gtk::Button,
    catch_up_button: gtk::Button,
    welcome: adw::StatusPage,
    join_button: gtk::Button,
    font_css: gtk::CssProvider,
}

pub struct App {
    application: adw::Application,
    w: Widgets,
    chat: ChatView,
    sidebar: Sidebar,
    users: UserList,
    runtime: tokio::runtime::Handle,
    events: Events,
    state: State,
    config: Config,
    config_path: PathBuf,
    networks: Vec<NetworkEntry>,
    next_network: NetworkId,
    current: Option<BufferId>,
    menu_kind: Option<Option<BufferKind>>,
    history: Vec<String>,
    history_position: Option<usize>,
    draft: String,
    completion: Option<Completion>,
    focus_on_join: HashSet<(NetworkId, String)>,
    join_keys: HashMap<(NetworkId, String), String>,
    users_wanted: bool,
    save_scheduled: bool,
    cloud: Option<CloudClient>,
    previews_seen: HashSet<(BufferId, String)>,
    previews_pending: usize,
    /// Unread messages a conversation had when it was opened, for catch-up.
    unread_when_opened: HashMap<BufferId, u32>,
    weak: WeakApp,
}

impl App {
    fn new(
        application: &adw::Application,
        runtime: tokio::runtime::Handle,
        events: Events,
        config: Config,
        config_path: PathBuf,
    ) -> Shared {
        let dark = adw::StyleManager::default().is_dark();
        let chat = ChatView::new(dark);
        let sidebar = Sidebar::new();
        let users = UserList::new();
        let w = build_widgets(application, &chat, &sidebar, &users);
        let shared = Rc::new(RefCell::new(App {
            application: application.clone(),
            w,
            chat,
            sidebar,
            users,
            runtime,
            events,
            state: State::new(),
            config,
            config_path,
            networks: Vec::new(),
            next_network: 1,
            current: None,
            menu_kind: None,
            history: Vec::new(),
            history_position: None,
            draft: String::new(),
            completion: None,
            focus_on_join: HashSet::new(),
            join_keys: HashMap::new(),
            users_wanted: true,
            cloud: None,
            previews_seen: HashSet::new(),
            previews_pending: 0,
            unread_when_opened: HashMap::new(),
            save_scheduled: false,
            weak: Weak::new(),
        }));
        shared.borrow_mut().weak = Rc::downgrade(&shared);
        connect_signals(&shared);
        install_actions(&shared);
        shared
    }

    fn start(&mut self, load_problem: Option<String>) {
        let preferences = self.config.preferences.clone();
        self.w.window.set_default_size(
            preferences.window_width.max(360),
            preferences.window_height.max(300),
        );
        if preferences.window_maximized {
            self.w.window.maximize();
        }
        self.apply_preferences(&preferences);
        self.update_cloud();

        for network in self.config.networks.clone() {
            self.add_network_entry(network);
        }
        match self
            .state
            .networks()
            .first()
            .map(|network| network.server_buffer().id)
        {
            Some(id) => self.select_buffer(id),
            None => self.select_fallback(),
        }
        let autoconnect: Vec<NetworkId> = self
            .networks
            .iter()
            .filter(|entry| entry.config.autoconnect)
            .map(|entry| entry.id)
            .collect();
        for id in autoconnect {
            self.connect(id);
        }
        if let Some(problem) = load_problem {
            self.toast(&problem);
        }
    }

    // ----- networks -----

    fn entry(&self, id: NetworkId) -> Option<&NetworkEntry> {
        self.networks.iter().find(|entry| entry.id == id)
    }

    fn current_network(&self) -> Option<NetworkId> {
        self.current
            .and_then(|id| self.state.buffer(id))
            .map(|(network, _)| network.id)
    }

    fn add_network_entry(&mut self, config: NetworkConfig) -> NetworkId {
        let id = self.next_network;
        self.next_network += 1;
        let changes = self
            .state
            .add_network(id, &config.display_name(), config.nickname.trim());
        self.networks.push(NetworkEntry {
            id,
            config,
            handle: None,
            task: None,
        });
        self.apply(changes);
        id
    }

    fn connect(&mut self, id: NetworkId) {
        let Some(entry) = self.entry(id) else {
            return;
        };
        if entry.running() {
            return;
        }
        if let Some(problem) = entry.config.problem() {
            let server = self
                .state
                .network(id)
                .map(|network| network.server_buffer().id);
            if let Some(server) = server {
                self.local(
                    server,
                    LineKind::Error,
                    &format!("Can't connect: {problem}."),
                );
            }
            return;
        }
        let config = ConnectionConfig {
            address: entry.config.address(),
            registration: entry.config.registration(),
            reconnect: ReconnectPolicy::default(),
            quit_message: APP_NAME.to_string(),
            websocket_keepalive: net::WEBSOCKET_KEEPALIVE,
        };
        let (handle, task) = net::spawn(&self.runtime, id, config, self.events.clone());
        if let Some(entry) = self.networks.iter_mut().find(|entry| entry.id == id) {
            entry.handle = Some(handle);
            entry.task = Some(task);
        }
        self.update_actions();
    }

    fn disconnect(&mut self, id: NetworkId, reason: Option<String>) {
        if let Some(handle) = self.entry(id).and_then(|entry| entry.handle.as_ref()) {
            handle.quit(reason);
        }
    }

    fn reconnect(&mut self, id: NetworkId) {
        match self.entry(id) {
            Some(entry) if entry.running() => {
                if let Some(handle) = &entry.handle {
                    handle.reconnect();
                }
            }
            Some(_) => self.connect(id),
            None => {}
        }
    }

    fn is_online(&self, id: NetworkId) -> bool {
        self.state
            .network(id)
            .is_some_and(|network| network.status == Status::Connected)
            && self.entry(id).is_some_and(NetworkEntry::running)
    }

    fn send(&self, id: NetworkId, msg: Message) -> bool {
        self.is_online(id)
            && self
                .entry(id)
                .and_then(|entry| entry.handle.as_ref())
                .is_some_and(|handle| handle.send(msg))
    }

    fn on_net_event(&mut self, id: NetworkId, event: NetEvent) {
        if event.is_final() {
            // Forget the handle only if it belongs to the task that ended, not
            // to a newer connection started meanwhile.
            if let Some(entry) = self.networks.iter_mut().find(|entry| entry.id == id)
                && entry.handle.as_ref().is_some_and(net::Handle::is_closed)
            {
                entry.handle = None;
                entry.task = None;
            }
        }
        let changes = self.state.handle_event(id, &event);
        self.apply(changes);
    }

    fn show_add_network(&mut self) {
        let weak = self.weak.clone();
        dialogs::network(&self.w.window, None, &default_nick(), move |config| {
            with_app(&weak, (), |app| app.add_network(config));
        });
    }

    fn add_network(&mut self, config: NetworkConfig) {
        let id = self.add_network_entry(config);
        self.save_now();
        if let Some(server) = self
            .state
            .network(id)
            .map(|network| network.server_buffer().id)
        {
            self.select_buffer(server);
            self.w.split.set_show_content(true);
        }
        self.connect(id);
    }

    fn show_edit_network(&mut self) {
        if let Some(id) = self.current_network() {
            self.edit_network(id);
        }
    }

    fn edit_network(&mut self, id: NetworkId) {
        let Some(entry) = self.entry(id) else {
            return;
        };
        let weak = self.weak.clone();
        dialogs::network(&self.w.window, Some(&entry.config), "", move |config| {
            with_app(&weak, (), |app| app.update_network(id, config));
        });
    }

    /// Asks again for the login the server turned away on the current network.
    fn show_log_in(&mut self) {
        let Some(id) = self.current_network() else {
            return;
        };
        let (Some(entry), Some(network)) = (self.entry(id), self.state.network(id)) else {
            return;
        };
        let config = &entry.config;
        let current = if network.status == Status::Refused(Refusal::PasswordIncorrect) {
            dialogs::Login::ServerPassword(config.server_password.clone())
        } else {
            // Account names are often the nickname.
            let name = match config.sasl_account.trim() {
                "" => config.nickname.trim(),
                name => name,
            };
            dialogs::Login::Account {
                name: name.to_string(),
                password: config.sasl_password.clone(),
            }
        };
        let label = self.state.network_label(network);
        let weak = self.weak.clone();
        dialogs::log_in(&self.w.window, &label, current, move |login| {
            with_app(&weak, (), |app| app.log_in(id, login));
        });
    }

    /// Saves a new login for a network, which then connects with it.
    fn log_in(&mut self, id: NetworkId, login: dialogs::Login) {
        let Some(entry) = self.entry(id) else {
            return;
        };
        let mut config = entry.config.clone();
        match login {
            dialogs::Login::Account { name, password } => {
                config.sasl_account = name;
                config.sasl_password = password;
            }
            dialogs::Login::ServerPassword(password) => config.server_password = password,
        }
        self.update_network(id, config);
    }

    fn update_network(&mut self, id: NetworkId, config: NetworkConfig) {
        let Some(entry) = self.networks.iter_mut().find(|entry| entry.id == id) else {
            return;
        };
        let needs_reconnect = entry.running() && connection_changed(&entry.config, &config);
        // A network the server turned away tries again with the new settings.
        let refused = !entry.running()
            && self
                .state
                .network(id)
                .is_some_and(|network| matches!(network.status, Status::Refused(_)));
        let name = config.display_name().to_string();
        let nick = config.nickname.trim().to_string();
        entry.config = config;
        let changes = self.state.update_network(id, &name, &nick);
        self.apply(changes);
        self.save_now();
        self.update_header();
        self.update_entry();
        if refused {
            self.connect(id);
        }
        if needs_reconnect {
            let toast = adw::Toast::builder()
                .title("The new settings apply when you reconnect")
                .button_label("Reconnect")
                .action_name("win.reconnect-network")
                .build();
            self.w.toasts.add_toast(toast);
        }
    }

    fn confirm_remove_network(&mut self) {
        if let Some(id) = self.current_network() {
            self.confirm_remove(id);
        }
    }

    fn confirm_remove(&mut self, id: NetworkId) {
        let name = self
            .state
            .network(id)
            .map(|network| self.state.network_label(network))
            .unwrap_or_default();
        let weak = self.weak.clone();
        dialogs::confirm_remove(&self.w.window, &name, move || {
            with_app(&weak, (), |app| app.remove_network(id));
        });
    }

    fn remove_network(&mut self, id: NetworkId) {
        self.disconnect(id, None);
        self.networks.retain(|entry| entry.id != id);
        let changes = self.state.remove_network(id);
        self.apply(changes);
        self.save_now();
    }

    // ----- applying model changes -----

    fn apply(&mut self, changes: Vec<Change>) {
        let mut layout = false;
        let mut users = false;
        for change in changes {
            match change {
                Change::Layout(_) => layout = true,
                Change::BufferRemoved(id) => {
                    self.chat.remove(id);
                    self.withdraw_notification(id);
                    if self.current == Some(id) {
                        self.current = None;
                    }
                    layout = true;
                }
                Change::Line(id, line) => {
                    self.chat.append(id, &line);
                    self.maybe_preview(id, &line);
                }
                Change::Topic(id) => {
                    if self.current == Some(id) {
                        self.update_header();
                    }
                }
                Change::Users(id) => users |= self.current == Some(id),
                Change::Activity(id) => {
                    self.sidebar.refresh(&self.state, id);
                    if self.current == Some(id) {
                        self.update_header();
                    }
                }
                Change::Status(network) => {
                    self.sidebar.refresh_network(&self.state, network);
                    if self.current_network() == Some(network) {
                        self.update_header();
                        self.update_entry();
                    }
                }
                Change::Nick(network) => {
                    // Two networks with one name are told apart by nickname.
                    self.sidebar.refresh_network(&self.state, network);
                    if self.current_network() == Some(network) {
                        self.update_entry();
                        self.update_header();
                    }
                }
                Change::Notify {
                    buffer,
                    title,
                    body,
                } => self.notify(buffer, &title, &body),
                Change::SelfJoined { network, channel } => self.on_self_joined(network, &channel),
                Change::SelfParted { network, channel } => self.forget_channel(network, &channel),
            }
        }
        if layout {
            self.sidebar.sync(&self.state, self.current);
            if self.current.is_none() {
                self.select_fallback();
            }
            self.update_view();
            // Adding or removing a network can change how others are named.
            self.update_header();
        }
        if users {
            self.refresh_users();
        }
    }

    fn select_buffer(&mut self, id: BufferId) {
        if self.state.buffer(id).is_none() {
            return;
        }
        if self.current != Some(id) {
            self.current = Some(id);
            self.chat.show(id);
            self.completion = None;
        }
        self.sidebar.select(Some(id));
        if let Some((_, buffer)) = self.state.buffer(id)
            && buffer.unread > 0
        {
            self.unread_when_opened.insert(id, buffer.unread);
        }
        let changes = self.state.set_view(Some(id), self.w.window.is_active());
        self.apply(changes);
        self.withdraw_notification(id);
        self.update_header();
        self.update_entry();
        self.update_actions();
        self.refresh_users();
        self.update_view();
    }

    /// Shows the first network, or nothing when there is none.
    fn select_fallback(&mut self) {
        match self
            .state
            .networks()
            .first()
            .map(|network| network.server_buffer().id)
        {
            Some(id) => self.select_buffer(id),
            None => {
                self.current = None;
                self.chat.show_none();
                let changes = self.state.set_view(None, self.w.window.is_active());
                self.apply(changes);
                self.update_header();
                self.update_entry();
                self.update_actions();
                self.refresh_users();
                self.update_view();
            }
        }
    }

    fn cycle_buffer(&mut self, step: isize) {
        if let Some(next) = self.current.and_then(|id| self.sidebar.neighbor(id, step)) {
            self.select_buffer(next);
        }
    }

    fn update_view(&self) {
        let page = if self.networks.is_empty() {
            "welcome"
        } else {
            "chat"
        };
        self.w.stack.set_visible_child_name(page);
    }

    fn update_header(&self) {
        self.update_banner();
        let Some((network, buffer)) = self.current.and_then(|id| self.state.buffer(id)) else {
            self.w.title.set_title(APP_NAME);
            self.w.title.set_subtitle("");
            self.w.title.set_tooltip_text(None);
            self.w.users_button.set_visible(false);
            return;
        };
        let topic = buffer.topic.as_deref().map(format::strip);
        let (title, subtitle) = match buffer.kind {
            BufferKind::Server => (self.state.network_label(network), network.status.describe()),
            BufferKind::Channel if !buffer.joined => {
                (buffer.name.clone(), "Not in this channel".to_string())
            }
            BufferKind::Channel => (buffer.name.clone(), topic.clone().unwrap_or_default()),
            BufferKind::Query => (buffer.name.clone(), self.state.network_label(network)),
        };
        self.w.title.set_title(&title);
        self.w.title.set_subtitle(&subtitle);
        self.w.title.set_tooltip_text(topic.as_deref());
        self.w.content_page.set_title(&title);

        let channel = buffer.kind == BufferKind::Channel;
        self.w.users_button.set_visible(channel);
        self.w
            .catch_up_button
            .set_visible(self.cloud.is_some() && buffer.kind != BufferKind::Server);
        let show_users = channel && self.users_wanted && !self.w.users_split.is_collapsed();
        if self.w.users_split.shows_sidebar() != show_users {
            self.w.users_split.set_show_sidebar(show_users);
        }
    }

    /// Shows the banner while the server turns away the current network's login.
    fn update_banner(&self) {
        let refusal = self
            .current
            .and_then(|id| self.state.buffer(id))
            .and_then(|(network, _)| match network.status {
                Status::Refused(refusal) => Some(refusal),
                _ => None,
            });
        if let Some(refusal) = refusal {
            self.w.banner.set_title(model::refusal_message(refusal));
        }
        self.w.banner.set_revealed(refusal.is_some());
    }

    fn update_entry(&self) {
        let current = self.current.and_then(|id| self.state.buffer(id));
        let placeholder = match current {
            Some((_, buffer)) if buffer.kind == BufferKind::Server => {
                "Type a command, like /join #channel".to_string()
            }
            Some((_, buffer)) => format!("Message {}", buffer.name),
            None => String::new(),
        };
        self.w.entry.set_placeholder_text(Some(&placeholder));
        self.w.entry.set_sensitive(current.is_some());
        match current {
            Some((network, _)) if !network.nick.is_empty() => {
                self.w.nick_button.set_label(&network.nick);
                self.w.nick_button.set_visible(true);
            }
            _ => self.w.nick_button.set_visible(false),
        }
    }

    fn update_actions(&mut self) {
        let network = self.current_network();
        let running = network
            .and_then(|id| self.entry(id))
            .is_some_and(NetworkEntry::running);
        let kind = self
            .current
            .and_then(|id| self.state.buffer(id))
            .map(|(_, buffer)| buffer.kind);
        let conversation = matches!(kind, Some(BufferKind::Channel | BufferKind::Query));
        for (name, enabled) in [
            ("connect-network", network.is_some() && !running),
            ("disconnect-network", running),
            ("reconnect-network", network.is_some()),
            ("edit-network", network.is_some()),
            ("remove-network", network.is_some()),
            ("close-buffer", conversation),
            ("clear-buffer", kind.is_some()),
        ] {
            if let Some(action) = self
                .w
                .window
                .lookup_action(name)
                .and_downcast::<gio::SimpleAction>()
            {
                action.set_enabled(enabled);
            }
        }
        if self.menu_kind != Some(kind) {
            self.menu_kind = Some(kind);
            self.w
                .menu_button
                .set_menu_model(Some(&conversation_menu(kind)));
            self.w.menu_button.set_visible(kind.is_some());
        }
    }

    fn refresh_users(&self) {
        let dark = adw::StyleManager::default().is_dark();
        match self.current.and_then(|id| self.state.buffer(id)) {
            Some((network, buffer)) if buffer.kind == BufferKind::Channel => {
                self.users.set_users(&network.sorted_users(buffer), dark);
            }
            _ => self.users.set_users(&[], dark),
        }
    }

    fn set_dark(&mut self, dark: bool) {
        self.chat.set_dark(dark);
        self.refresh_users();
    }

    fn on_focus_change(&mut self) {
        let focused = self.w.window.is_active();
        let changes = self.state.set_view(self.current, focused);
        self.apply(changes);
        if focused && let Some(id) = self.current {
            self.withdraw_notification(id);
        }
    }

    fn notify(&self, buffer: BufferId, title: &str, body: &str) {
        if !self.config.preferences.notifications {
            return;
        }
        if self.w.window.is_active() && self.current == Some(buffer) {
            return;
        }
        let notification = gio::Notification::new(title);
        notification.set_body(Some(body));
        notification
            .set_default_action_and_target_value("app.open-buffer", Some(&buffer.0.to_variant()));
        self.application
            .send_notification(Some(&notification_id(buffer)), &notification);
    }

    fn withdraw_notification(&self, buffer: BufferId) {
        self.application
            .withdraw_notification(&notification_id(buffer));
    }

    fn toast(&self, text: &str) {
        self.w.toasts.add_toast(adw::Toast::new(text));
    }

    fn local(&mut self, buffer: BufferId, kind: LineKind, text: &str) {
        let changes = self.state.local_line(buffer, kind, text);
        self.apply(changes);
    }

    // ----- typing -----

    fn submit(&mut self) {
        let text = self.w.entry.text().to_string();
        if text.trim().is_empty() {
            return;
        }
        self.w.entry.set_text("");
        self.remember(text.clone());
        self.completion = None;
        let Some(id) = self.current else {
            return;
        };
        let Some((network, actions)) = self.state.buffer(id).map(|(network, buffer)| {
            let context = Context {
                kind: buffer.kind,
                name: &buffer.name,
                isupport: &network.isupport,
            };
            (network.id, input::plan(&text, &context))
        }) else {
            return;
        };
        for action in actions {
            self.perform(network, id, action);
        }
    }

    fn perform(&mut self, network: NetworkId, buffer: BufferId, action: Action) {
        match action {
            Action::Send(msg) => {
                if !self.send(network, msg) {
                    self.local(buffer, LineKind::Error, NOT_CONNECTED);
                }
            }
            Action::Say { target, text, kind } => self.say(network, buffer, &target, &text, kind),
            Action::Join(channels) => {
                if !self.is_online(network) {
                    self.local(buffer, LineKind::Error, NOT_CONNECTED);
                    return;
                }
                let casemapping = self
                    .state
                    .network(network)
                    .map(|n| n.casemapping())
                    .unwrap_or_default();
                if let Some(first) = channels.first() {
                    self.focus_on_join
                        .insert((network, casemapping.fold(&first.name)));
                }
                for channel in &channels {
                    if let Some(key) = &channel.key {
                        self.join_keys
                            .insert((network, casemapping.fold(&channel.name)), key.clone());
                    }
                }
                for msg in net::join_messages(&channels) {
                    self.send(network, msg);
                }
            }
            Action::OpenQuery(nick) => self.open_query(network, &nick),
            Action::Close => self.close_buffer(buffer),
            Action::Clear => self.chat.clear(buffer),
            Action::Connect => self.connect(network),
            Action::Disconnect(reason) => self.disconnect(network, reason),
            Action::Reconnect => self.reconnect(network),
            Action::Info(text) => self.local(buffer, LineKind::Info, &text),
            Action::Error(text) => self.local(buffer, LineKind::Error, &text),
            Action::Summarize(count) => self.summarize(buffer, count),
            Action::Translate { language, text } => self.translate(buffer, language, text),
            Action::Ask(question) => self.ask(buffer, &question),
        }
    }

    /// Sends text to a channel or user, in as many messages as it needs, and
    /// shows it.
    fn say(
        &mut self,
        network: NetworkId,
        buffer: BufferId,
        target: &str,
        text: &str,
        kind: SayKind,
    ) {
        if !self.is_online(network) {
            self.local(buffer, LineKind::Error, NOT_CONNECTED);
            return;
        }
        let Some((nick, userhost)) = self
            .state
            .network(network)
            .map(|n| (n.nick.clone(), n.userhost.clone()))
        else {
            return;
        };
        let max = input::max_text_bytes(&nick, userhost.as_deref(), target, kind);
        for chunk in input::split_text(text, max) {
            let (msg, line_kind) = match kind {
                SayKind::Message => (Message::privmsg(target, &chunk), LineKind::Message),
                SayKind::Action => (
                    Message::privmsg(target, &ctcp::encode("ACTION", &chunk)),
                    LineKind::Action,
                ),
                SayKind::Notice => (Message::notice(target, &chunk), LineKind::Notice),
            };
            self.send(network, msg);
            let changes = self.state.own_message(network, target, &chunk, line_kind);
            self.apply(changes);
        }
    }

    fn open_query(&mut self, network: NetworkId, nick: &str) {
        let (id, changes) = self.state.open_query(network, nick);
        self.apply(changes);
        if let Some(id) = id {
            self.select_buffer(id);
            self.w.split.set_show_content(true);
        }
    }

    fn open_query_from_list(&mut self, position: u32) {
        if let (Some(nick), Some(network)) = (self.users.nick_at(position), self.current_network())
        {
            self.open_query(network, &nick);
        }
    }

    /// Leaves a channel or closes a private conversation.
    fn close_buffer(&mut self, id: BufferId) {
        let Some((network, buffer)) = self.state.buffer(id) else {
            return;
        };
        if buffer.kind == BufferKind::Server {
            return;
        }
        let (network, kind, name, joined) =
            (network.id, buffer.kind, buffer.name.clone(), buffer.joined);
        if kind == BufferKind::Channel {
            if joined {
                self.send(network, Message::new("PART", &[&name]));
            }
            self.forget_channel(network, &name);
        }
        // Closing the open conversation moves to the one above it; closing
        // another, from its menu, keeps the open one.
        let next = (self.current == Some(id))
            .then(|| self.sidebar.neighbor(id, -1))
            .flatten()
            .filter(|next| *next != id);
        let changes = self.state.close_buffer(id);
        self.apply(changes);
        if let Some(next) = next {
            self.select_buffer(next);
        }
    }

    // ----- row menus -----

    /// The network a conversation belongs to.
    fn network_of(&self, id: BufferId) -> Option<NetworkId> {
        self.state.buffer(id).map(|(network, _)| network.id)
    }

    /// Opens the menu of the row at a point in the sidebar.
    fn open_row_menu_at(&self, x: f64, y: f64) {
        if let Some(id) = self.sidebar.id_at_y(y) {
            self.open_row_menu(id, &gdk::Rectangle::new(x as i32, y as i32, 1, 1));
        }
    }

    /// Opens the menu of the row with keyboard focus.
    fn open_focused_row_menu(&self) -> bool {
        match self.sidebar.focused() {
            Some((id, area)) => {
                self.open_row_menu(id, &area);
                true
            }
            None => false,
        }
    }

    fn open_row_menu(&self, id: BufferId, area: &gdk::Rectangle) {
        let Some((network, buffer)) = self.state.buffer(id) else {
            return;
        };
        let running = self.entry(network.id).is_some_and(NetworkEntry::running);
        let menu = row_menu(id, buffer.kind, running);
        self.sidebar.open_menu(&menu, area);
    }

    /// Joined channels are remembered for the next start.
    fn on_self_joined(&mut self, network: NetworkId, channel: &str) {
        let casemapping = self
            .state
            .network(network)
            .map(|n| n.casemapping())
            .unwrap_or_default();
        let folded = casemapping.fold(channel);
        let key = self.join_keys.remove(&(network, folded.clone()));
        let mut added = false;
        if let Some(entry) = self.networks.iter_mut().find(|entry| entry.id == network) {
            let known = entry.config.channels.iter().any(|known| {
                ChannelJoin::parse(known)
                    .is_some_and(|known| casemapping.fold(&known.name) == folded)
            });
            if !known {
                entry.config.channels.push(match key {
                    Some(key) => format!("{channel} {key}"),
                    None => channel.to_string(),
                });
                added = true;
            }
        }
        if added {
            self.schedule_save();
        }
        if self.focus_on_join.remove(&(network, folded))
            && let Some(id) = self.state.find_buffer(network, channel)
        {
            self.select_buffer(id);
            self.w.split.set_show_content(true);
        }
    }

    fn forget_channel(&mut self, network: NetworkId, channel: &str) {
        let casemapping = self
            .state
            .network(network)
            .map(|n| n.casemapping())
            .unwrap_or_default();
        let folded = casemapping.fold(channel);
        let mut removed = false;
        if let Some(entry) = self.networks.iter_mut().find(|entry| entry.id == network) {
            let before = entry.config.channels.len();
            entry.config.channels.retain(|known| {
                ChannelJoin::parse(known)
                    .is_none_or(|known| casemapping.fold(&known.name) != folded)
            });
            removed = entry.config.channels.len() != before;
        }
        if removed {
            self.schedule_save();
        }
    }

    fn on_entry_key(&mut self, key: gdk::Key, modifiers: gdk::ModifierType) -> glib::Propagation {
        // META is Cmd on a Mac.
        let plain = !modifiers.intersects(
            gdk::ModifierType::CONTROL_MASK
                | gdk::ModifierType::ALT_MASK
                | gdk::ModifierType::SUPER_MASK
                | gdk::ModifierType::META_MASK
                | gdk::ModifierType::SHIFT_MASK,
        );
        match key {
            gdk::Key::Tab if plain => self.complete(),
            gdk::Key::Up if plain => self.history_back(),
            gdk::Key::Down if plain => self.history_forward(),
            gdk::Key::Page_Up if plain => self.chat.scroll_page(-1.0),
            gdk::Key::Page_Down if plain => self.chat.scroll_page(1.0),
            _ => {
                let modifier_only = matches!(
                    key,
                    gdk::Key::Shift_L
                        | gdk::Key::Shift_R
                        | gdk::Key::Control_L
                        | gdk::Key::Control_R
                        | gdk::Key::Alt_L
                        | gdk::Key::Alt_R
                );
                if !modifier_only {
                    self.completion = None;
                }
                return glib::Propagation::Proceed;
            }
        }
        glib::Propagation::Stop
    }

    fn complete(&mut self) {
        let text = self.w.entry.text().to_string();
        let cursor = usize::try_from(self.w.entry.position()).unwrap_or(0);
        let cycling = self
            .completion
            .as_ref()
            .is_some_and(|completion| completion.result == text);
        if !cycling {
            let start = input::word_start(&text, cursor);
            let prefix: String = text
                .chars()
                .skip(start)
                .take(cursor.saturating_sub(start))
                .collect();
            let candidates = self.completion_candidates(&prefix, start == 0);
            if candidates.is_empty() {
                self.completion = None;
                return;
            }
            self.completion = Some(Completion {
                start,
                end: cursor,
                original: text,
                candidates,
                index: 0,
                result: String::new(),
            });
        } else if let Some(completion) = self.completion.as_mut() {
            completion.index = (completion.index + 1) % completion.candidates.len();
        }
        let Some(completion) = self.completion.as_mut() else {
            return;
        };
        let (result, position) = input::replace_range(
            &completion.original,
            completion.start,
            completion.end,
            &completion.candidates[completion.index],
        );
        completion.result.clone_from(&result);
        self.w.entry.set_text(&result);
        self.w
            .entry
            .set_position(i32::try_from(position).unwrap_or(-1));
    }

    fn completion_candidates(&self, prefix: &str, at_line_start: bool) -> Vec<String> {
        let Some((network, buffer)) = self.current.and_then(|id| self.state.buffer(id)) else {
            return Vec::new();
        };
        let casemapping = network.casemapping();
        let present: HashSet<String> = buffer
            .users()
            .map(|user| casemapping.fold(&user.nick))
            .collect();
        // People who spoke recently first, then everyone else by name.
        let mut nicks: Vec<&str> = buffer
            .recent_speakers()
            .filter(|nick| present.contains(&casemapping.fold(nick)))
            .collect();
        let mut everyone: Vec<&str> = buffer.users().map(|user| user.nick.as_str()).collect();
        everyone.sort_by_key(|nick| casemapping.fold(nick));
        nicks.extend(everyone);
        if buffer.kind == BufferKind::Query {
            nicks.push(&buffer.name);
        }
        nicks.retain(|nick| !network.is_me(nick));
        let channels: Vec<&str> = network
            .buffers()
            .iter()
            .filter(|buffer| buffer.kind == BufferKind::Channel)
            .map(|buffer| buffer.name.as_str())
            .collect();
        input::completions(prefix, at_line_start, &nicks, &channels, &network.isupport)
    }

    fn remember(&mut self, text: String) {
        if self.history.last() != Some(&text) {
            self.history.push(text);
            if self.history.len() > HISTORY {
                self.history.remove(0);
            }
        }
        self.history_position = None;
    }

    fn history_back(&mut self) {
        if self.history.is_empty() {
            return;
        }
        let position = match self.history_position {
            None => {
                self.draft = self.w.entry.text().to_string();
                self.history.len() - 1
            }
            Some(position) => position.saturating_sub(1),
        };
        self.history_position = Some(position);
        self.set_entry_text(&self.history[position].clone());
    }

    fn history_forward(&mut self) {
        let Some(position) = self.history_position else {
            return;
        };
        if position + 1 < self.history.len() {
            self.history_position = Some(position + 1);
            self.set_entry_text(&self.history[position + 1].clone());
        } else {
            self.history_position = None;
            self.set_entry_text(&self.draft.clone());
        }
    }

    fn set_entry_text(&self, text: &str) {
        self.w.entry.set_text(text);
        self.w.entry.set_position(-1);
    }

    // ----- cloud features -----

    /// Rebuilds the cloud client from the preferences.
    fn update_cloud(&mut self) {
        let preferences = &self.config.preferences;
        self.cloud = CloudClient::new(&preferences.cloud_url, &preferences.cloud_token);
        // The cloud service hosts the Chat App network.
        let network = network_address(&preferences.cloud_url).is_some();
        self.w.join_button.set_visible(network);
        self.w.welcome.set_description(Some(if network {
            "Join the Chat App network, or add any IRC network, to start chatting."
        } else {
            "Add an IRC network to start chatting."
        }));
        if let Some(action) = self
            .w
            .window
            .lookup_action("join-network")
            .and_downcast::<gio::SimpleAction>()
        {
            action.set_enabled(network);
        }
        self.update_header();
    }

    /// Adds the network hosted by the cloud service, or goes to it when it is
    /// already there, and opens its lobby.
    fn join_chat_app_network(&mut self) {
        let Some(address) = network_address(&self.config.preferences.cloud_url) else {
            self.toast("Set the cloud service address in Preferences first");
            return;
        };
        let existing = self
            .networks
            .iter()
            .find(|entry| entry.config.host.trim().eq_ignore_ascii_case(&address))
            .map(|entry| entry.id);
        let id = match existing {
            Some(id) => {
                if let Some(server) = self.state.network(id).map(|n| n.server_buffer().id) {
                    self.select_buffer(server);
                    self.w.split.set_show_content(true);
                }
                self.connect(id);
                id
            }
            None => {
                self.add_network(NetworkConfig {
                    name: "Chat App".to_string(),
                    host: address,
                    nickname: default_nick(),
                    channels: vec![LOBBY.to_string()],
                    ..NetworkConfig::default()
                });
                match self.networks.last() {
                    Some(entry) => entry.id,
                    None => return,
                }
            }
        };
        self.focus_on_join.insert((id, LOBBY.to_string()));
    }

    /// The cloud client, or an explanation in `buffer` when it is not set up.
    fn cloud_for(&mut self, buffer: BufferId) -> Option<CloudClient> {
        if self.cloud.is_none() {
            self.local(buffer, LineKind::Error, CLOUD_OFF);
        }
        self.cloud.clone()
    }

    /// Runs a cloud request on the network runtime and hands the result back
    /// to the window.
    fn run_cloud<T: Send + 'static>(
        &self,
        work: impl Future<Output = T> + Send + 'static,
        done: impl FnOnce(&mut App, T) + 'static,
    ) {
        let task = self.runtime.spawn(work);
        let weak = self.weak.clone();
        glib::spawn_future_local(async move {
            let Ok(result) = task.await else {
                return;
            };
            if let Some(shared) = weak.upgrade() {
                done(&mut shared.borrow_mut(), result);
            }
        });
    }

    /// The conversation's name, our nick and its last `count` messages.
    fn conversation(
        &self,
        buffer: BufferId,
        count: usize,
    ) -> Option<(String, String, Vec<CloudLine>)> {
        let (network, conversation) = self.state.buffer(buffer)?;
        let lines = conversation
            .history(count)
            .map(|spoken| CloudLine {
                time: spoken.time.format("%H:%M").to_string(),
                nick: spoken.nick.clone(),
                text: spoken.text.clone(),
            })
            .collect();
        Some((conversation.name.clone(), network.nick.clone(), lines))
    }

    fn summarize(&mut self, buffer: BufferId, count: Option<usize>) {
        let Some(kind) = self.state.buffer(buffer).map(|(_, b)| b.kind) else {
            return;
        };
        if kind == BufferKind::Server {
            self.local(
                buffer,
                LineKind::Error,
                "Summaries work in channels and private conversations.",
            );
            return;
        }
        let Some(client) = self.cloud_for(buffer) else {
            return;
        };
        // What was unread when the conversation was opened, or the last 50.
        let unread = self.unread_when_opened.get(&buffer).copied().unwrap_or(0) as usize;
        let count = count.unwrap_or(if unread >= 5 { unread.min(500) } else { 50 });
        let Some((conversation, nick, lines)) = self.conversation(buffer, count) else {
            return;
        };
        if lines.is_empty() {
            self.local(buffer, LineKind::Info, "Nothing to summarize yet.");
            return;
        }
        let language = self.config.preferences.language.clone();
        self.local(
            buffer,
            LineKind::Info,
            &format!("Summarizing the last {} messages…", lines.len()),
        );
        self.run_cloud(
            async move {
                client
                    .summarize(&conversation, &lines, &nick, &language)
                    .await
            },
            move |app, result| match result {
                Ok(summary) => {
                    app.local(buffer, LineKind::Assistant, &format!("Catch-up\n{summary}"))
                }
                Err(err) => app.local(buffer, LineKind::Error, &err.0),
            },
        );
    }

    fn translate(&mut self, buffer: BufferId, language: Option<String>, text: Option<String>) {
        if let Some(language) = &language
            && !language.chars().all(|c| c.is_alphabetic() || c == '-')
        {
            self.local(
                buffer,
                LineKind::Error,
                "Name the language in words, like /translate German.",
            );
            return;
        }
        let Some(client) = self.cloud_for(buffer) else {
            return;
        };
        let target = language.unwrap_or_else(|| self.config.preferences.language.clone());
        match text {
            // Your own text: the translation goes into the message box to check and send.
            Some(text) => {
                self.local(
                    buffer,
                    LineKind::Info,
                    &format!("Translating into {target}…"),
                );
                self.run_cloud(
                    async move { client.translate(&text, &target).await },
                    move |app, result| match result {
                        Ok(translation) if app.current == Some(buffer) => {
                            app.w.entry.set_text(&translation);
                            app.w.entry.grab_focus();
                            app.w.entry.set_position(-1);
                        }
                        Ok(translation) => app.local(buffer, LineKind::Assistant, &translation),
                        Err(err) => app.local(buffer, LineKind::Error, &err.0),
                    },
                );
            }
            // Otherwise the newest message from someone else.
            None => {
                let last = self
                    .state
                    .buffer(buffer)
                    .and_then(|(_, b)| b.last_from_others())
                    .map(|spoken| (spoken.nick.clone(), spoken.text.clone()));
                let Some((nick, original)) = last else {
                    self.local(
                        buffer,
                        LineKind::Info,
                        "There is no message to translate yet.",
                    );
                    return;
                };
                self.run_cloud(
                    async move { client.translate(&original, &target).await },
                    move |app, result| match result {
                        Ok(translation) => app.local(
                            buffer,
                            LineKind::Assistant,
                            &format!("{nick}: {translation}"),
                        ),
                        Err(err) => app.local(buffer, LineKind::Error, &err.0),
                    },
                );
            }
        }
    }

    fn translate_selection(&mut self) {
        let Some(buffer) = self.current else {
            return;
        };
        let text_buffer = self.chat.view.buffer();
        let Some((start, end)) = text_buffer.selection_bounds() else {
            self.toast("Select some text to translate first.");
            return;
        };
        let selected = text_buffer.text(&start, &end, false).to_string();
        let selected = selected.trim();
        if selected.is_empty() {
            return;
        }
        let Some(client) = self.cloud_for(buffer) else {
            return;
        };
        let text = selected.to_string();
        let target = self.config.preferences.language.clone();
        self.run_cloud(
            async move { client.translate(&text, &target).await },
            move |app, result| match result {
                Ok(translation) => app.local(buffer, LineKind::Assistant, &translation),
                Err(err) => app.local(buffer, LineKind::Error, &err.0),
            },
        );
    }

    fn ask(&mut self, buffer: BufferId, question: &str) {
        let Some(client) = self.cloud_for(buffer) else {
            return;
        };
        let (conversation, nick, lines) = self
            .conversation(buffer, ASK_CONTEXT_LINES)
            .unwrap_or_default();
        let question = question.to_string();
        self.local(buffer, LineKind::Info, &format!("You asked: {question}"));
        self.run_cloud(
            async move { client.ask(&question, &conversation, &lines, &nick).await },
            move |app, result| match result {
                Ok(answer) => app.local(buffer, LineKind::Assistant, &answer),
                Err(err) => app.local(buffer, LineKind::Error, &err.0),
            },
        );
    }

    /// Shows what the first link in a message points to, once per link.
    fn maybe_preview(&mut self, buffer: BufferId, line: &chat_app::model::Line) {
        if !self.config.preferences.link_previews || !line.kind.is_message() {
            return;
        }
        let Some(client) = self.cloud.clone() else {
            return;
        };
        if self
            .state
            .buffer(buffer)
            .is_none_or(|(_, b)| b.kind == BufferKind::Server)
        {
            return;
        }
        let plain = format::strip(&line.text);
        let Some(range) = format::find_urls(&plain).into_iter().next() else {
            return;
        };
        let mut link = plain[range].to_string();
        if link.to_ascii_lowercase().starts_with("www.") {
            link = format!("https://{link}");
        }
        if self.previews_pending >= MAX_PENDING_PREVIEWS
            || !self.previews_seen.insert((buffer, link.clone()))
        {
            return;
        }
        self.previews_pending += 1;
        self.run_cloud(
            async move { client.preview(&link).await },
            move |app, result| {
                app.previews_pending = app.previews_pending.saturating_sub(1);
                match result {
                    Ok(Some(preview)) => {
                        app.local(buffer, LineKind::Preview, &preview.summary_line())
                    }
                    Ok(None) => {}
                    Err(err) => log::debug!("No link preview: {err}"),
                }
            },
        );
    }

    /// Checks the cloud settings from the preferences window.
    fn test_cloud(
        &self,
        url: String,
        token: String,
        report: Box<dyn FnOnce(Result<String, String>)>,
    ) {
        let Some(client) = CloudClient::new(&url, &token) else {
            report(Err("Enter an https:// address and the device token.".into()));
            return;
        };
        self.run_cloud(async move { client.me().await }, move |_, result| {
            report(result.map_err(|err| err.0));
        });
    }

    // ----- preferences and settings -----

    fn apply_preferences(&mut self, preferences: &Preferences) {
        self.chat.set_show_time(preferences.show_timestamps);
        self.chat.set_show_events(preferences.show_joins_parts);
        self.w
            .font_css
            .load_from_string(&font_css(&preferences.font));
        // Column widths depend on the font; measure once the new style is in.
        let weak = self.weak.clone();
        glib::idle_add_local_once(move || with_app(&weak, (), |app| app.chat.relayout()));
    }

    fn show_preferences(&mut self) {
        let weak = self.weak.clone();
        dialogs::preferences(
            &self.w.window,
            &self.config.preferences,
            self.chat.current_font(),
            move |preferences| with_app(&weak, (), |app| app.set_preferences(preferences)),
            {
                let weak = self.weak.clone();
                move |url, token, report| {
                    with_app(&weak, (), |app| app.test_cloud(url, token, report));
                }
            },
        );
    }

    fn set_preferences(&mut self, preferences: Preferences) {
        self.apply_preferences(&preferences);
        let stored = &self.config.preferences;
        self.config.preferences = Preferences {
            window_width: stored.window_width,
            window_height: stored.window_height,
            window_maximized: stored.window_maximized,
            ..preferences
        };
        self.update_cloud();
        self.schedule_save();
    }

    fn schedule_save(&mut self) {
        if self.save_scheduled {
            return;
        }
        self.save_scheduled = true;
        let weak = self.weak.clone();
        glib::timeout_add_local(SAVE_DELAY, move || {
            let Some(shared) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            let Ok(mut app) = shared.try_borrow_mut() else {
                return glib::ControlFlow::Continue;
            };
            app.save_scheduled = false;
            app.save_now();
            glib::ControlFlow::Break
        });
    }

    fn save_now(&mut self) {
        self.config.networks = self
            .networks
            .iter()
            .map(|entry| entry.config.clone())
            .collect();
        if let Err(err) = self.config.save(&self.config_path) {
            log::error!("Could not save {}: {err}", self.config_path.display());
            self.toast(&format!("Settings could not be saved: {err}"));
        }
    }

    /// Saves the window size, then says goodbye to every server.
    fn shutdown(&mut self) {
        let maximized = self.w.window.is_maximized();
        if !maximized {
            let (width, height) = self.w.window.default_size();
            self.config.preferences.window_width = width;
            self.config.preferences.window_height = height;
        }
        self.config.preferences.window_maximized = maximized;
        self.save_now();

        let mut tasks = Vec::new();
        for entry in &mut self.networks {
            if let Some(handle) = entry.handle.take() {
                handle.quit(None);
            }
            tasks.extend(entry.task.take());
        }
        if !tasks.is_empty() {
            // Give the QUIT messages a moment to reach the servers.
            let _ = self.runtime.block_on(async move {
                tokio::time::timeout(Duration::from_millis(1500), async {
                    for task in tasks {
                        let _ = task.await;
                    }
                })
                .await
            });
        }
    }
}

fn build_widgets(
    application: &adw::Application,
    chat: &ChatView,
    sidebar: &Sidebar,
    users: &UserList,
) -> Widgets {
    // Sidebar: networks and conversations.
    let primary_menu = gio::Menu::new();
    let section = gio::Menu::new();
    section.append(Some("_Add Network…"), Some("win.add-network"));
    section.append(Some("_Join the Chat App Network"), Some("win.join-network"));
    primary_menu.append_section(None, &section);
    let section = gio::Menu::new();
    section.append(Some("_Preferences"), Some("win.preferences"));
    section.append(Some("_About Chat App"), Some("win.about"));
    section.append(Some("_Quit"), Some("app.quit"));
    primary_menu.append_section(None, &section);

    let add_button = gtk::Button::builder()
        .icon_name("list-add-symbolic")
        .tooltip_text("Add Network")
        .action_name("win.add-network")
        .build();
    let primary_button = gtk::MenuButton::builder()
        .icon_name("open-menu-symbolic")
        .tooltip_text("Main Menu")
        .menu_model(&primary_menu)
        .primary(true)
        .build();
    let sidebar_header = adw::HeaderBar::builder()
        .title_widget(&adw::WindowTitle::new(APP_NAME, ""))
        .build();
    sidebar_header.pack_start(&add_button);
    sidebar_header.pack_end(&primary_button);
    let sidebar_view = adw::ToolbarView::new();
    sidebar_view.add_top_bar(&sidebar_header);
    sidebar_view.set_content(Some(&sidebar.widget));
    let sidebar_page = adw::NavigationPage::builder()
        .title(APP_NAME)
        .tag("sidebar")
        .child(&sidebar_view)
        .build();

    // Conversation: header, messages with the user list beside them, input.
    let title = adw::WindowTitle::new(APP_NAME, "");
    let users_button = gtk::ToggleButton::builder()
        .icon_name("system-users-symbolic")
        .tooltip_text("Show Users")
        .active(true)
        .build();
    let menu_button = gtk::MenuButton::builder()
        .icon_name("view-more-symbolic")
        .tooltip_text("Conversation Menu")
        .build();
    let content_header = adw::HeaderBar::builder().title_widget(&title).build();
    let catch_up_button = gtk::Button::builder()
        .icon_name("chat-app-sparkle-symbolic")
        .tooltip_text("Catch Up: summarize what you missed")
        .action_name("win.catch-up")
        .visible(false)
        .build();
    content_header.pack_end(&menu_button);
    content_header.pack_end(&users_button);
    content_header.pack_end(&catch_up_button);

    let users_split = adw::OverlaySplitView::builder()
        .sidebar_position(gtk::PackType::End)
        .sidebar(&users.widget)
        .content(&chat.scroller)
        .min_sidebar_width(160.0)
        .max_sidebar_width(230.0)
        .sidebar_width_fraction(0.2)
        .build();
    users_button
        .bind_property("active", &users_split, "show-sidebar")
        .bidirectional()
        .sync_create()
        .build();

    let nick_button = gtk::Button::builder()
        .css_classes(["flat", "nick-button"])
        .tooltip_text("Change your nickname")
        .visible(false)
        .build();
    let entry = gtk::Entry::builder()
        .hexpand(true)
        .show_emoji_icon(true)
        .enable_emoji_completion(true)
        .build();
    let input_bar = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .spacing(6)
        .margin_top(6)
        .margin_bottom(6)
        .margin_start(6)
        .margin_end(6)
        .build();
    input_bar.append(&nick_button);
    input_bar.append(&entry);

    let chat_view = adw::ToolbarView::builder()
        .bottom_bar_style(adw::ToolbarStyle::Raised)
        .build();
    chat_view.add_top_bar(&content_header);
    let banner = adw::Banner::builder()
        .button_label("Log In…")
        .use_markup(false)
        .build();
    banner.set_action_name(Some("win.log-in"));
    chat_view.add_top_bar(&banner);
    chat_view.set_content(Some(&users_split));
    chat_view.add_bottom_bar(&input_bar);

    // Shown until the first network is added.
    let join_button = gtk::Button::builder()
        .label("_Join the Chat App Network")
        .use_underline(true)
        .css_classes(["pill", "suggested-action"])
        .action_name("win.join-network")
        .visible(false)
        .build();
    let welcome_button = gtk::Button::builder()
        .label("_Add a Network")
        .use_underline(true)
        .css_classes(["pill"])
        .action_name("win.add-network")
        .build();
    let welcome_buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .halign(gtk::Align::Center)
        .build();
    welcome_buttons.append(&join_button);
    welcome_buttons.append(&welcome_button);
    let welcome = adw::StatusPage::builder()
        .icon_name(APP_ID)
        .title("Welcome to Chat App")
        .description("Add an IRC network to start chatting.")
        .child(&welcome_buttons)
        .build();
    let welcome_view = adw::ToolbarView::new();
    welcome_view.add_top_bar(&adw::HeaderBar::new());
    welcome_view.set_content(Some(&welcome));

    let stack = gtk::Stack::new();
    stack.add_named(&welcome_view, Some("welcome"));
    stack.add_named(&chat_view, Some("chat"));
    let content_page = adw::NavigationPage::builder()
        .title(APP_NAME)
        .tag("content")
        .child(&stack)
        .build();

    let split = adw::NavigationSplitView::builder()
        .sidebar(&sidebar_page)
        .content(&content_page)
        .min_sidebar_width(200.0)
        .max_sidebar_width(280.0)
        .build();
    let toasts = adw::ToastOverlay::new();
    toasts.set_child(Some(&split));

    let window = adw::ApplicationWindow::builder()
        .application(application)
        .title(APP_NAME)
        .width_request(360)
        .height_request(300)
        .content(&toasts)
        .build();

    // Narrow windows show one pane at a time and the user list as an overlay.
    let medium = adw::Breakpoint::new(
        adw::BreakpointCondition::parse("max-width: 900sp").expect("valid breakpoint"),
    );
    medium.add_setter(&users_split, "collapsed", Some(&true.to_value()));
    let narrow = adw::Breakpoint::new(
        adw::BreakpointCondition::parse("max-width: 640sp").expect("valid breakpoint"),
    );
    narrow.add_setter(&users_split, "collapsed", Some(&true.to_value()));
    narrow.add_setter(&split, "collapsed", Some(&true.to_value()));
    window.add_breakpoint(medium);
    window.add_breakpoint(narrow);

    let font_css = gtk::CssProvider::new();
    if let Some(display) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &font_css,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }

    Widgets {
        window,
        toasts,
        split,
        content_page,
        stack,
        title,
        banner,
        users_split,
        users_button,
        menu_button,
        entry,
        nick_button,
        catch_up_button,
        welcome,
        join_button,
        font_css,
    }
}

fn connect_signals(shared: &Shared) {
    let app = shared.borrow();
    let weak = Rc::downgrade(shared);

    {
        let weak = weak.clone();
        app.sidebar.list.connect_row_selected(move |_, row| {
            let Some(index) = row.map(gtk::ListBoxRow::index) else {
                return;
            };
            with_app(&weak, (), |app| {
                if let Some(id) = app.sidebar.id_at(index) {
                    app.select_buffer(id);
                }
            });
        });
    }
    {
        let weak = weak.clone();
        app.sidebar.list.connect_row_activated(move |_, _| {
            with_app(&weak, (), |app| app.w.split.set_show_content(true));
        });
    }
    // Each row has a menu: right-click, press and hold, or the Menu key.
    {
        let click = gtk::GestureClick::new();
        click.set_button(gdk::BUTTON_SECONDARY);
        let on_click = weak.clone();
        click.connect_pressed(move |gesture, _, x, y| {
            gesture.set_state(gtk::EventSequenceState::Claimed);
            with_app(&on_click, (), |app| app.open_row_menu_at(x, y));
        });
        app.sidebar.list.add_controller(click);

        let hold = gtk::GestureLongPress::new();
        hold.set_touch_only(true);
        let on_hold = weak.clone();
        hold.connect_pressed(move |gesture, x, y| {
            gesture.set_state(gtk::EventSequenceState::Claimed);
            with_app(&on_hold, (), |app| app.open_row_menu_at(x, y));
        });
        app.sidebar.list.add_controller(hold);

        let on_key = weak.clone();
        let open = gtk::CallbackAction::new(move |_, _| {
            if with_app(&on_key, false, |app| app.open_focused_row_menu()) {
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        });
        let keys = gtk::ShortcutController::new();
        keys.add_shortcut(gtk::Shortcut::new(
            gtk::ShortcutTrigger::parse_string("<Shift>F10|Menu"),
            Some(open),
        ));
        app.sidebar.list.add_controller(keys);
    }
    {
        let weak = weak.clone();
        app.w
            .entry
            .connect_activate(move |_| with_app(&weak, (), App::submit));
    }
    {
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = weak.clone();
        keys.connect_key_pressed(move |_, key, _, modifiers| {
            with_app(&weak, glib::Propagation::Proceed, |app| {
                app.on_entry_key(key, modifiers)
            })
        });
        app.w.entry.add_controller(keys);
    }
    {
        // Typing while the message view has focus goes to the input.
        let keys = gtk::EventControllerKey::new();
        let entry = app.w.entry.clone();
        keys.connect_key_pressed(move |controller, key, _, modifiers| {
            forward_typing(controller, &entry, key, modifiers)
        });
        app.chat.view.add_controller(keys);
        let extra = gio::Menu::new();
        extra.append(
            Some("_Translate Selection"),
            Some("win.translate-selection"),
        );
        app.chat.view.set_extra_menu(Some(&extra));
    }
    {
        let weak = weak.clone();
        app.users.view.connect_activate(move |_, position| {
            with_app(&weak, (), |app| app.open_query_from_list(position));
        });
    }
    {
        let entry = app.w.entry.clone();
        app.w.nick_button.connect_clicked(move |_| {
            entry.set_text("/nick ");
            entry.grab_focus();
            entry.set_position(-1);
        });
    }
    {
        let weak = weak.clone();
        app.w.users_button.connect_toggled(move |button| {
            let active = button.is_active();
            with_app(&weak, (), |app| app.users_wanted = active);
        });
    }
    {
        let weak = weak.clone();
        app.w
            .window
            .connect_is_active_notify(move |_| with_app(&weak, (), App::on_focus_change));
    }
    {
        let weak = weak.clone();
        adw::StyleManager::default().connect_dark_notify(move |manager| {
            let dark = manager.is_dark();
            with_app(&weak, (), |app| app.set_dark(dark));
        });
    }
    {
        let weak = weak.clone();
        app.chat
            .view
            .connect_realize(move |_| with_app(&weak, (), |app| app.chat.relayout()));
    }
    {
        // The window owns the app from here on.
        let shared = shared.clone();
        app.w.window.connect_close_request(move |_| {
            if let Ok(mut app) = shared.try_borrow_mut() {
                app.shutdown();
            }
            glib::Propagation::Proceed
        });
    }
}

fn install_actions(shared: &Shared) {
    let (window, application) = {
        let app = shared.borrow();
        (app.w.window.clone(), app.application.clone())
    };
    let weak = Rc::downgrade(shared);
    let add = |name: &str, run: fn(&mut App)| {
        let action = gio::SimpleAction::new(name, None);
        let weak = weak.clone();
        action.connect_activate(move |_, _| with_app(&weak, (), run));
        window.add_action(&action);
    };
    add("add-network", App::show_add_network);
    add("join-network", App::join_chat_app_network);
    add("edit-network", App::show_edit_network);
    add("log-in", App::show_log_in);
    add("remove-network", App::confirm_remove_network);
    add("connect-network", |app| {
        if let Some(id) = app.current_network() {
            app.connect(id);
        }
    });
    add("disconnect-network", |app| {
        if let Some(id) = app.current_network() {
            app.disconnect(id, None);
        }
    });
    add("reconnect-network", |app| {
        if let Some(id) = app.current_network() {
            app.reconnect(id);
        }
    });
    add("close-buffer", |app| {
        if let Some(id) = app.current {
            app.close_buffer(id);
        }
    });
    add("clear-buffer", |app| {
        if let Some(id) = app.current {
            app.chat.clear(id);
        }
    });
    add("next-buffer", |app| app.cycle_buffer(1));
    add("previous-buffer", |app| app.cycle_buffer(-1));
    add("focus-entry", |app| {
        app.w.entry.grab_focus();
    });
    add("preferences", App::show_preferences);
    add("catch-up", |app| {
        if let Some(id) = app.current {
            app.summarize(id, None);
        }
    });
    add("translate-selection", App::translate_selection);
    add("about", |app| dialogs::about(&app.w.window));

    // The same, for the row a sidebar menu was opened on: the target is the
    // row's conversation, so the open conversation stays as it is.
    let add_for_row = |name: &str, run: fn(&mut App, BufferId)| {
        let action = gio::SimpleAction::new(name, Some(glib::VariantTy::UINT64));
        let weak = weak.clone();
        action.connect_activate(move |_, parameter| {
            if let Some(id) = parameter.and_then(glib::Variant::get::<u64>) {
                with_app(&weak, (), |app| run(app, BufferId(id)));
            }
        });
        window.add_action(&action);
    };
    add_for_row("row-connect", |app, id| {
        if let Some(network) = app.network_of(id) {
            app.connect(network);
        }
    });
    add_for_row("row-disconnect", |app, id| {
        if let Some(network) = app.network_of(id) {
            app.disconnect(network, None);
        }
    });
    add_for_row("row-reconnect", |app, id| {
        if let Some(network) = app.network_of(id) {
            app.reconnect(network);
        }
    });
    add_for_row("row-edit-network", |app, id| {
        if let Some(network) = app.network_of(id) {
            app.edit_network(network);
        }
    });
    add_for_row("row-remove-network", |app, id| {
        if let Some(network) = app.network_of(id) {
            app.confirm_remove(network);
        }
    });
    add_for_row("row-clear", |app, id| app.chat.clear(id));
    add_for_row("row-close", App::close_buffer);

    let quit = gio::SimpleAction::new("quit", None);
    {
        let application = application.clone();
        quit.connect_activate(move |_, _| {
            for window in application.windows() {
                window.close();
            }
        });
    }
    application.add_action(&quit);

    // Clicking a notification opens its conversation.
    let open = gio::SimpleAction::new("open-buffer", Some(glib::VariantTy::UINT64));
    open.connect_activate(move |_, parameter| {
        let Some(id) = parameter.and_then(glib::Variant::get::<u64>) else {
            return;
        };
        with_app(&weak, (), |app| {
            app.w.window.present();
            app.select_buffer(BufferId(id));
            app.w.split.set_show_content(true);
        });
    });
    application.add_action(&open);

    for (action, accels) in [
        // <Primary> is Ctrl, or Cmd on a Mac.
        ("app.quit", &["<Primary>q"][..]),
        ("win.add-network", &["<Primary>n"]),
        ("win.preferences", &["<Primary>comma"]),
        ("win.close-buffer", &["<Primary>w"]),
        ("win.next-buffer", &["<Alt>Down", "<Primary>Page_Down"]),
        ("win.previous-buffer", &["<Alt>Up", "<Primary>Page_Up"]),
        ("win.focus-entry", &["<Primary>l"]),
    ] {
        application.set_accels_for_action(action, accels);
    }
}

/// Moves a typed character from the message view to the input box.
fn forward_typing(
    controller: &gtk::EventControllerKey,
    entry: &gtk::Entry,
    key: gdk::Key,
    modifiers: gdk::ModifierType,
) -> glib::Propagation {
    let shortcut = modifiers.intersects(
        gdk::ModifierType::CONTROL_MASK
            | gdk::ModifierType::ALT_MASK
            | gdk::ModifierType::SUPER_MASK
            | gdk::ModifierType::META_MASK,
    );
    let printable = key.to_unicode().is_some_and(|c| !c.is_control());
    if shortcut || !printable {
        return glib::Propagation::Proceed;
    }
    entry.grab_focus_without_selecting();
    let target = entry
        .delegate()
        .and_then(|delegate| delegate.dynamic_cast::<gtk::Widget>().ok());
    match target {
        Some(target) if controller.forward(&target) => glib::Propagation::Stop,
        _ => glib::Propagation::Proceed,
    }
}

fn conversation_menu(kind: Option<BufferKind>) -> gio::Menu {
    let menu = gio::Menu::new();
    let connection = gio::Menu::new();
    connection.append(Some("_Connect"), Some("win.connect-network"));
    connection.append(Some("_Disconnect"), Some("win.disconnect-network"));
    connection.append(Some("_Reconnect"), Some("win.reconnect-network"));
    menu.append_section(None, &connection);
    let network = gio::Menu::new();
    network.append(Some("_Edit Network…"), Some("win.edit-network"));
    network.append(Some("Re_move Network…"), Some("win.remove-network"));
    menu.append_section(None, &network);
    let conversation = gio::Menu::new();
    conversation.append(Some("C_lear Messages"), Some("win.clear-buffer"));
    match kind {
        Some(BufferKind::Channel) => {
            conversation.append(Some("_Leave Channel"), Some("win.close-buffer"))
        }
        Some(BufferKind::Query) => {
            conversation.append(Some("Close _Conversation"), Some("win.close-buffer"))
        }
        _ => {}
    }
    menu.append_section(None, &conversation);
    menu
}

/// The menu of a sidebar row. A network's row has what applies to the
/// network as it is now; a conversation's row has what applies to it.
fn row_menu(id: BufferId, kind: BufferKind, running: bool) -> gio::Menu {
    let target = id.0.to_variant();
    let item = |label: &str, action: &str| {
        let item = gio::MenuItem::new(Some(label), None);
        item.set_action_and_target_value(Some(action), Some(&target));
        item
    };
    let menu = gio::Menu::new();
    match kind {
        BufferKind::Server => {
            let connection = gio::Menu::new();
            if running {
                connection.append_item(&item("_Disconnect", "win.row-disconnect"));
                connection.append_item(&item("_Reconnect", "win.row-reconnect"));
            } else {
                connection.append_item(&item("_Connect", "win.row-connect"));
            }
            menu.append_section(None, &connection);
            let network = gio::Menu::new();
            network.append_item(&item("_Edit Network…", "win.row-edit-network"));
            network.append_item(&item("Re_move Network…", "win.row-remove-network"));
            menu.append_section(None, &network);
        }
        BufferKind::Channel | BufferKind::Query => {
            let close = if kind == BufferKind::Channel {
                "_Leave Channel"
            } else {
                "Close _Conversation"
            };
            menu.append_item(&item("C_lear Messages", "win.row-clear"));
            menu.append_item(&item(close, "win.row-close"));
        }
    }
    menu
}

fn notification_id(buffer: BufferId) -> String {
    format!("conversation-{}", buffer.0)
}

/// Whether the new settings change how the app connects or logs in.
fn connection_changed(old: &NetworkConfig, new: &NetworkConfig) -> bool {
    let comparable = NetworkConfig {
        name: new.name.clone(),
        channels: new.channels.clone(),
        autoconnect: new.autoconnect,
        ..old.clone()
    };
    comparable != *new
}

/// A first nickname suggestion, from the login name.
fn default_nick() -> String {
    let login = glib::user_name().to_string_lossy().into_owned();
    let nick: String = login
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
        .take(16)
        .collect();
    match nick.chars().next() {
        Some(first) if first.is_ascii_alphabetic() => nick,
        _ => format!("chatter{}", std::process::id() % 1000),
    }
}

/// CSS that applies the chosen message font.
fn font_css(font: &str) -> String {
    if font.trim().is_empty() {
        return String::new();
    }
    let description = pango::FontDescription::from_string(font);
    let mut rules = Vec::new();
    if let Some(family) = description.family() {
        rules.push(format!(
            "font-family: \"{}\";",
            family.replace(['"', '\\'], "")
        ));
    }
    if description.size() > 0 {
        let size = f64::from(description.size()) / f64::from(pango::SCALE);
        let unit = if description.is_size_absolute() {
            "px"
        } else {
            "pt"
        };
        rules.push(format!("font-size: {size}{unit};"));
    }
    rules.push(format!(
        "font-weight: {};",
        description.weight().into_glib()
    ));
    if description.style() == pango::Style::Italic {
        rules.push("font-style: italic;".to_string());
    }
    format!(".chat-view {{ {} }}", rules.join(" "))
}
