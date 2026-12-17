//! Chat App downloads on a network's website: which file suits the
//! visitor's computer, the "Get Chat App" part of the page, and the files
//! behind `/download/<name>`. The files are the latest release's, passed
//! through under the website's own address.

/// Where the latest release's files are.
pub const RELEASE_FILES: &str = "https://github.com/bobvasic/chat-app/releases/latest/download";

/// The kind of computer a visitor uses, as far as the browser tells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    Windows,
    Mac,
    Linux,
    /// A phone, a tablet, or a browser that doesn't say.
    Other,
}

/// One download: its name in `/download/<name>`, the release file behind
/// it, and who it is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Download {
    pub name: &'static str,
    pub file: &'static str,
    pub label: &'static str,
}

pub const WINDOWS: Download = Download {
    name: "windows",
    file: "ChatApp-Windows-Setup.exe",
    label: "Windows",
};
pub const MAC: Download = Download {
    name: "mac",
    file: "ChatApp-Mac-Apple-Silicon.dmg",
    label: "Mac with an Apple chip",
};
pub const MAC_INTEL: Download = Download {
    name: "mac-intel",
    file: "ChatApp-Mac-Intel.dmg",
    label: "Mac with an Intel processor",
};
pub const DEBIAN: Download = Download {
    name: "linux-deb",
    file: "ChatApp-Linux-amd64.deb",
    label: "Ubuntu, Debian and Mint",
};
pub const LINUX: Download = Download {
    name: "linux",
    file: "ChatApp-Linux.flatpak",
    label: "Other Linux",
};
pub const ALL: [Download; 5] = [WINDOWS, MAC, MAC_INTEL, DEBIAN, LINUX];

/// The visitor's platform, from the `Sec-CH-UA-Platform` hint when the
/// browser sends one, otherwise from its user agent.
pub fn platform(user_agent: &str, hint: Option<&str>) -> Platform {
    match hint.map(|hint| hint.trim().trim_matches('"')) {
        Some("Windows") => return Platform::Windows,
        Some("macOS") => return Platform::Mac,
        Some("Linux") => return Platform::Linux,
        Some("Android" | "iOS" | "Chrome OS" | "Chromium OS") => return Platform::Other,
        _ => {}
    }
    let has = |word: &str| user_agent.contains(word);
    if ["Android", "iPhone", "iPad", "CrOS"].into_iter().any(has) {
        Platform::Other
    } else if has("Windows") {
        Platform::Windows
    } else if has("Macintosh") || has("Mac OS X") {
        Platform::Mac
    } else if has("Linux") || has("X11") {
        Platform::Linux
    } else {
        Platform::Other
    }
}

/// The download behind `/download/<name>`. A Mac browser that says it runs
/// on an Intel processor (`Sec-CH-UA-Arch: "x86"`) gets the Intel build.
pub fn find(name: &str, arch_hint: Option<&str>) -> Option<Download> {
    let download = ALL.into_iter().find(|download| download.name == name)?;
    let intel = arch_hint.is_some_and(|arch| arch.trim().trim_matches('"') == "x86");
    Some(if download == MAC && intel {
        MAC_INTEL
    } else {
        download
    })
}

/// The "Get Chat App" part of the page: a button for the visitor's
/// computer, what to expect the first time, and the other downloads.
pub fn section(platform: Platform) -> String {
    let (buttons, note, shown): (String, &str, &[Download]) = match platform {
        Platform::Windows => (
            button(WINDOWS, "Download for Windows", true),
            "For Windows 10 and 11. If Windows says it protected your PC, choose \
             <b>More info</b>, then <b>Run anyway</b>.",
            &[WINDOWS],
        ),
        Platform::Mac => (
            button(MAC, "Download for Mac", true),
            "For macOS 15 or later. Open the download and drag Chat App onto \
             Applications. The first time you open it, macOS may say it can't check \
             the app: open <b>System Settings → Privacy &amp; Security</b> and choose \
             <b>Open Anyway</b>.",
            &[MAC],
        ),
        Platform::Linux => (
            format!(
                "{}{}",
                button(DEBIAN, "Download for Ubuntu and Debian", true),
                button(LINUX, "Other Linux", false)
            ),
            "Ubuntu 24.04, Debian 13, Linux Mint 22 or later: open the file to install \
             it. On other distributions, open <b>Other Linux</b> with your software \
             center.",
            &[DEBIAN, LINUX],
        ),
        Platform::Other => (
            [WINDOWS, MAC, DEBIAN, LINUX]
                .into_iter()
                .map(|download| button(download, download.label, false))
                .collect(),
            "Chat App is for Windows, Mac and Linux computers.",
            &[WINDOWS, MAC, DEBIAN, LINUX],
        ),
    };
    let others: Vec<String> = ALL
        .into_iter()
        .filter(|download| !shown.contains(download))
        .map(|download| {
            format!(
                "<a href=/download/{} download>{}</a>",
                download.name, download.label
            )
        })
        .collect();
    format!(
        "<section class=get><h2>Get Chat App</h2><div class=buttons>{buttons}</div>\
<p>{note}</p><p class=also>Also for {}.</p></section>",
        others.join(" · ")
    )
}

fn button(download: Download, text: &str, main: bool) -> String {
    let class = if main { "button" } else { "button quiet" };
    format!(
        "<a class=\"{class}\" href=/download/{} download>{text}</a>",
        download.name
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOWS_CHROME: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
         (KHTML, like Gecko) Chrome/141.0.0.0 Safari/537.36";
    const MAC_SAFARI: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) \
         AppleWebKit/605.1.15 (KHTML, like Gecko) Version/19.1 Safari/605.1.15";
    const LINUX_FIREFOX: &str =
        "Mozilla/5.0 (X11; Ubuntu; Linux x86_64; rv:146.0) Gecko/20100101 Firefox/146.0";
    const ANDROID: &str = "Mozilla/5.0 (Linux; Android 16; Pixel 9) AppleWebKit/537.36 \
         (KHTML, like Gecko) Chrome/141.0.0.0 Mobile Safari/537.36";
    const IPHONE: &str = "Mozilla/5.0 (iPhone; CPU iPhone OS 19_1 like Mac OS X) \
         AppleWebKit/605.1.15 (KHTML, like Gecko) Version/19.1 Mobile/15E148 Safari/604.1";

    #[test]
    fn tells_computers_apart() {
        assert_eq!(platform(WINDOWS_CHROME, None), Platform::Windows);
        assert_eq!(platform(MAC_SAFARI, None), Platform::Mac);
        assert_eq!(platform(LINUX_FIREFOX, None), Platform::Linux);
        assert_eq!(platform(ANDROID, None), Platform::Other);
        assert_eq!(platform(IPHONE, None), Platform::Other);
        assert_eq!(platform("curl/8.17", None), Platform::Other);
        // The client hint wins over the user agent.
        assert_eq!(platform(WINDOWS_CHROME, Some("\"macOS\"")), Platform::Mac);
        assert_eq!(
            platform(LINUX_FIREFOX, Some("\"Android\"")),
            Platform::Other
        );
        assert_eq!(platform(MAC_SAFARI, Some("\"Unknown\"")), Platform::Mac);
    }

    #[test]
    fn finds_the_file_behind_each_address() {
        assert_eq!(find("windows", None), Some(WINDOWS));
        assert_eq!(find("linux", None).unwrap().file, "ChatApp-Linux.flatpak");
        assert_eq!(find("mac", None), Some(MAC));
        assert_eq!(find("mac", Some("\"arm\"")), Some(MAC));
        assert_eq!(find("mac", Some("\"x86\"")), Some(MAC_INTEL));
        assert_eq!(find("mac-intel", None), Some(MAC_INTEL));
        assert_eq!(find("../secrets", None), None);
        assert_eq!(find("", None), None);
    }

    #[test]
    fn offers_the_visitors_download_first() {
        let windows = section(Platform::Windows);
        assert!(windows.contains("href=/download/windows download>Download for Windows"));
        assert!(windows.contains("Run anyway"));
        assert!(windows.contains("Also for <a href=/download/mac download>"));
        assert!(!windows.contains("Also for <a href=/download/windows"));

        let mac = section(Platform::Mac);
        assert!(mac.contains("Download for Mac"));
        assert!(mac.contains("Open Anyway"));
        assert!(mac.contains("/download/mac-intel download>Mac with an Intel processor"));

        let linux = section(Platform::Linux);
        assert!(linux.contains("Download for Ubuntu and Debian"));
        assert!(linux.contains("class=\"button quiet\" href=/download/linux download>Other Linux"));

        let other = section(Platform::Other);
        assert!(other.contains("for Windows, Mac and Linux computers"));
        assert_eq!(other.matches("class=\"button quiet\"").count(), 4);
        assert!(other.contains("Also for <a href=/download/mac-intel"));
        for page in [windows, mac, linux, other] {
            assert!(!page.contains("<script"));
            assert!(!page.contains("github"));
        }
    }
}
