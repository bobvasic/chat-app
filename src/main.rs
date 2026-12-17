//! Chat App: a desktop IRC client for Linux, Mac and Windows.

// On Windows, no console window opens behind the app.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod ui;

use std::time::Duration;

use adw::prelude::*;
use gtk::{gio, glib};

fn main() -> glib::ExitCode {
    #[cfg(target_os = "macos")]
    mac::use_bundled_files();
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
        .flags(application_flags())
        .resource_base_path("/io/github/bobvasic/ChatApp")
        .build();
    application.connect_startup(|_| gtk::Window::set_default_icon_name(chat_app::APP_ID));
    let network = runtime.handle().clone();
    application.connect_activate(move |application| ui::activate(application, &network));

    let code = application.run();
    runtime.shutdown_timeout(Duration::from_secs(1));
    code
}

/// On Linux a second launch brings up the open window. Mac and Windows have
/// no session bus for that, so the app doesn't look for one there.
fn application_flags() -> gio::ApplicationFlags {
    if cfg!(any(windows, target_os = "macos")) {
        gio::ApplicationFlags::NON_UNIQUE
    } else {
        gio::ApplicationFlags::empty()
    }
}

/// The Mac app bundle carries the files GTK needs: icons, settings schemas
/// and the SVG image loader, under `Contents/Resources`.
#[cfg(target_os = "macos")]
mod mac {
    use std::path::Path;

    pub fn use_bundled_files() {
        let Ok(program) = std::env::current_exe() else {
            return;
        };
        let Some(contents) = program.parent().and_then(Path::parent) else {
            return;
        };
        let resources = contents.join("Resources");
        let share = resources.join("share");
        if !share.is_dir() {
            // Not running from the bundle.
            return;
        }
        // SAFETY: this runs first in `main`, before any other thread exists.
        unsafe {
            std::env::set_var("XDG_DATA_DIRS", &share);
            std::env::set_var("GSETTINGS_SCHEMA_DIR", share.join("glib-2.0/schemas"));
        }
        // The loader list names its files by full path, which is only known now.
        let loaders = resources.join("lib/gdk-pixbuf-2.0/2.10.0");
        let Ok(template) = std::fs::read_to_string(loaders.join("loaders.cache.in")) else {
            return;
        };
        let list = template.replace("@LOADERS_DIR@", &loaders.join("loaders").to_string_lossy());
        let folder = std::env::temp_dir().join(chat_app::APP_ID);
        let file = folder.join("loaders.cache");
        if std::fs::create_dir_all(&folder).is_ok() && std::fs::write(&file, list).is_ok() {
            // SAFETY: as above.
            unsafe { std::env::set_var("GDK_PIXBUF_MODULE_FILE", &file) };
        }
    }
}
