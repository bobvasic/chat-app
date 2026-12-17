fn main() {
    glib_build_tools::compile_resources(
        &["data"],
        "data/resources.gresource.xml",
        "chat-app.gresource",
    );
    // The Windows program file carries the app's icon and name.
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut resources = winresource::WindowsResource::new();
        resources
            .set_icon("data/icons/windows/io.github.bobvasic.ChatApp.ico")
            .set("ProductName", "Chat App")
            .set("FileDescription", "Chat App");
        resources
            .compile()
            .expect("the Windows resources could not be compiled");
    }
}
