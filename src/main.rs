//! Chat App: a desktop IRC client for Linux.

mod ui;

use std::time::Duration;

use adw::prelude::*;
use gtk::{gio, glib};

fn main() -> glib::ExitCode {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
    gio::resources_register_include!("chat-app.gresource")
        .expect("the bundled resources are valid");

    // The network side runs on its own threads so the window never waits on it.
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("chat-app-network")
        .enable_all()
        .build()
        .expect("could not start the network runtime");

    glib::set_application_name(chat_app::APP_NAME);
    let application = adw::Application::builder()
        .application_id(chat_app::APP_ID)
        .resource_base_path("/io/github/bobvasic/ChatApp")
        .build();
    application.connect_startup(|_| gtk::Window::set_default_icon_name(chat_app::APP_ID));
    let network = runtime.handle().clone();
    application.connect_activate(move |application| ui::activate(application, &network));

    let code = application.run();
    runtime.shutdown_timeout(Duration::from_secs(1));
    code
}
