use std::path::{Path, PathBuf};

use super::{Group, Kind, Kind::Dir, Label, collect, commands};

type Rules = &'static [(&'static str, Kind)];

const BROWSER: &str = "Page and graphics caches. Keeps history, passwords, and settings.";
const PACKAGES: &str = "Packages will download again the next time you install them.";
const PYTHON: &str = "Python package cache. Keeps virtual environments.";

// Only named cache directories are disposable inside a Chromium profile.
macro_rules! chromium {
    ($root:literal, $bundle:literal, $profile:literal) => {
        &[
            (concat!("Library/Caches/", $root), Dir),
            (concat!("Library/Caches/", $bundle), Dir),
            (
                concat!("Library/Application Support/", $profile, "/Default/Cache"),
                Dir,
            ),
            (
                concat!(
                    "Library/Application Support/",
                    $profile,
                    "/Default/Code Cache"
                ),
                Dir,
            ),
            (
                concat!(
                    "Library/Application Support/",
                    $profile,
                    "/Default/GPUCache"
                ),
                Dir,
            ),
            (
                concat!("Library/Application Support/", $profile, "/Profile */Cache"),
                Dir,
            ),
            (
                concat!(
                    "Library/Application Support/",
                    $profile,
                    "/Profile */Code Cache"
                ),
                Dir,
            ),
            (
                concat!(
                    "Library/Application Support/",
                    $profile,
                    "/Profile */GPUCache"
                ),
                Dir,
            ),
            (
                concat!("Library/Application Support/", $profile, "/ShaderCache"),
                Dir,
            ),
            (
                concat!("Library/Application Support/", $profile, "/GrShaderCache"),
                Dir,
            ),
        ]
    };
}

pub(super) const BROWSERS: &[(Label, &str, Rules)] = &[
    (
        ("safari-cache", "Safari Cache", BROWSER),
        "Safari.app",
        &[
            ("Library/Caches/com.apple.Safari", Dir),
            ("Library/Caches/com.apple.Safari.SearchHelper", Dir),
            (
                "Library/Containers/com.apple.Safari/Data/Library/Caches/com.apple.Safari",
                Dir,
            ),
        ],
    ),
    (
        ("chrome-app-cache", "Google Chrome Cache", BROWSER),
        "Google Chrome.app",
        chromium!("Google/Chrome", "com.google.Chrome", "Google/Chrome"),
    ),
    (
        ("firefox-cache", "Firefox Cache", BROWSER),
        "Firefox.app",
        &[
            ("Library/Caches/Firefox", Dir),
            ("Library/Caches/org.mozilla.firefox", Dir),
        ],
    ),
    (
        ("yandex-cache", "Yandex Browser Cache", BROWSER),
        "Yandex.app",
        chromium!(
            "Yandex/YandexBrowser",
            "ru.yandex.desktop.yandex-browser",
            "Yandex/YandexBrowser"
        ),
    ),
    (
        ("arc-cache", "Arc Cache", BROWSER),
        "Arc.app",
        chromium!("Arc", "company.thebrowser.Browser", "Arc/User Data"),
    ),
    (
        ("edge-cache", "Microsoft Edge Cache", BROWSER),
        "Microsoft Edge.app",
        chromium!("Microsoft Edge", "com.microsoft.edgemac", "Microsoft Edge"),
    ),
    (
        ("brave-cache", "Brave Cache", BROWSER),
        "Brave Browser.app",
        chromium!(
            "BraveSoftware/Brave-Browser",
            "com.brave.Browser",
            "BraveSoftware/Brave-Browser"
        ),
    ),
    (
        ("chromium-cache", "Chromium Cache", BROWSER),
        "Chromium.app",
        chromium!("Chromium", "org.chromium.Chromium", "Chromium"),
    ),
    (
        ("vivaldi-cache", "Vivaldi Cache", BROWSER),
        "Vivaldi.app",
        chromium!("Vivaldi", "com.vivaldi.Vivaldi", "Vivaldi"),
    ),
    (
        ("opera-cache", "Opera Cache", BROWSER),
        "Opera.app",
        &[
            ("Library/Caches/com.operasoftware.Opera", Dir),
            (
                "Library/Application Support/com.operasoftware.Opera/Code Cache",
                Dir,
            ),
            (
                "Library/Application Support/com.operasoftware.Opera/GPUCache",
                Dir,
            ),
        ],
    ),
    (
        ("zen-cache", "Zen Cache", BROWSER),
        "Zen.app",
        &[
            ("Library/Caches/zen", Dir),
            ("Library/Caches/app.zen-browser.zen", Dir),
        ],
    ),
];

pub(super) const TOOLS: &[(Label, &[&str], Rules)] = &[
    (
        ("npm-cache", "npm Cache", PACKAGES),
        &["npm"],
        &[(".npm/_cacache", Dir)],
    ),
    (
        ("pnpm-cache", "pnpm Cache", PACKAGES),
        &["pnpm"],
        &[
            ("Library/pnpm/store", Dir),
            (".pnpm-store", Dir),
            (".local/share/pnpm/store", Dir),
            ("Library/Caches/pnpm", Dir),
            (".cache/pnpm", Dir),
        ],
    ),
    (
        ("yarn-cache", "Yarn Cache", PACKAGES),
        &["yarn"],
        &[
            ("Library/Caches/Yarn", Dir),
            (".cache/yarn", Dir),
            (".yarn/cache", Dir),
            (".yarn/berry/cache", Dir),
        ],
    ),
    (
        ("bun-cache", "Bun Cache", PACKAGES),
        &["bun"],
        &[(".bun/install/cache", Dir)],
    ),
    (
        ("deno-cache", "Deno Cache", PACKAGES),
        &["deno"],
        &[
            ("Library/Caches/deno/gen", Dir),
            ("Library/Caches/deno/npm", Dir),
            ("Library/Caches/deno/remote", Dir),
        ],
    ),
    (
        ("pip-cache", "pip Cache", PYTHON),
        &["pip", "pip3"],
        &[("Library/Caches/pip", Dir), (".cache/pip", Dir)],
    ),
    (
        ("uv-cache", "uv Cache", PYTHON),
        &["uv"],
        &[("Library/Caches/uv", Dir), (".cache/uv", Dir)],
    ),
    (
        ("poetry-cache", "Poetry Cache", PYTHON),
        &["poetry"],
        &[
            ("Library/Caches/pypoetry/cache", Dir),
            ("Library/Caches/pypoetry/artifacts", Dir),
            (".cache/pypoetry/cache", Dir),
            (".cache/pypoetry/artifacts", Dir),
        ],
    ),
    (
        ("pod-cache", "CocoaPods Cache", PACKAGES),
        &["pod"],
        &[("Library/Caches/CocoaPods", Dir)],
    ),
    (
        ("swiftpm-cache", "SwiftPM Cache", PACKAGES),
        &["swift"],
        &[("Library/Caches/org.swift.swiftpm", Dir)],
    ),
    (
        ("go-mod-cache", "Go Modules Cache", PACKAGES),
        &["go"],
        &[("[gG]o/pkg/mod/cache", Dir)],
    ),
    (
        ("cargo-cache", "Cargo Cache", PACKAGES),
        &["cargo"],
        &[(".cargo/registry/cache", Dir)],
    ),
    (
        (
            "rustup-cache",
            "rustup Download Cache",
            "Downloaded Rust packages. Keeps installed compilers and components.",
        ),
        &["rustup"],
        &[(".rustup/downloads", Dir)],
    ),
    (
        (
            "ccache-cache",
            "ccache Cache",
            "Compiled C and C++ files. Keeps ccache settings.",
        ),
        &["ccache"],
        &[
            ("Library/Caches/ccache/[0-9a-f]", Dir),
            (".cache/ccache/[0-9a-f]", Dir),
            (".ccache/[0-9a-f]", Dir),
        ],
    ),
    (
        ("composer-cache", "Composer Cache", PACKAGES),
        &["composer"],
        &[
            ("Library/Caches/composer", Dir),
            (".cache/composer", Dir),
            (".composer/cache", Dir),
        ],
    ),
    (
        ("homebrew-cache-files", "Homebrew Cache", PACKAGES),
        &["brew"],
        &[("Library/Caches/Homebrew", Dir)],
    ),
    (
        (
            "gradle-cache",
            "Gradle Cache",
            "Build and dependency caches in ~/.gradle/caches.",
        ),
        &["gradle"],
        &[(".gradle/caches", Dir)],
    ),
    (
        (
            "pyenv-cache",
            "pyenv Cache",
            "pyenv and pyenv-virtualenv downloads in ~/.pyenv/cache. Keeps installed versions and environments.",
        ),
        &["pyenv"],
        &[(".pyenv/cache", Dir)],
    ),
];

pub(super) fn add_installed(home: &Path, system: &Path, groups: &mut Vec<Group>) {
    let mut add = |(id, title, _): Label, found: &dyn Fn() -> bool| {
        if !groups
            .iter()
            .any(|g| g.id.trim_end_matches("-command") == id)
            && found()
        {
            groups.push(Group {
                id,
                title,
                detail: "Your selection is saved, but there's nothing to review right now.",
                risky: false,
                paths: Vec::new(),
                command: None,
            });
        }
    };
    for &(label, app, _) in BROWSERS {
        add(label, &|| {
            system.join("Applications").join(app).is_dir()
                || home.join("Applications").join(app).is_dir()
        });
    }
    for &(label, names, _) in TOOLS {
        add(label, &|| {
            names.iter().any(|name| {
                commands::find_tool(system, name).is_some()
                    || [
                        ".local/bin",
                        ".cargo/bin",
                        ".bun/bin",
                        ".deno/bin",
                        "Library/pnpm",
                        ".pyenv/bin",
                    ]
                    .iter()
                    .any(|dir| commands::executable(&home.join(dir).join(name)))
            })
        });
    }
}

pub(super) const GROUPS: &[(Label, Rules)] = &[
    (
        (
            "webkit-cache",
            "Shared WebKit Cache",
            "Safari and other apps use the WebKit network cache.",
        ),
        &[("Library/Caches/com.apple.WebKit.Networking", Dir)],
    ),
    (
        (
            "xcode-tool-caches",
            "Xcode and Simulator Caches",
            "Xcode, CoreSimulator, and SwiftUI Previews caches. Keeps devices and archives.",
        ),
        &[
            ("Library/Caches/com.apple.dt.Xcode", Dir),
            ("Library/Developer/CoreSimulator/Caches", Dir),
            ("Library/Developer/Xcode/UserData/Previews", Dir),
        ],
    ),
    (
        (
            "go-build-cache",
            "Go Build Cache",
            "The next build may take longer.",
        ),
        &[("Library/Caches/go-build", Dir)],
    ),
    (
        (
            "sccache-cache",
            "sccache Cache",
            "Compiled C, C++, and Rust files.",
        ),
        &[("Library/Caches/sccache", Dir), (".cache/sccache", Dir)],
    ),
    (
        ("zig-cache", "Zig Cache", "The next build may take longer."),
        &[(".cache/zig", Dir)],
    ),
    (
        (
            "editor-caches",
            "VS Code, Cursor, and JetBrains Caches",
            "Editor and IDE caches. Keeps extensions, settings, and projects.",
        ),
        &[
            ("Library/Caches/com.microsoft.VSCode", Dir),
            ("Library/Caches/com.todesktop.runtime.Cursor", Dir),
            ("Library/Caches/JetBrains/*/caches", Dir),
            ("Library/Caches/JetBrains/*/index", Dir),
            ("Library/Application Support/Code/Cache", Dir),
            ("Library/Application Support/Code/CachedData", Dir),
            ("Library/Application Support/Code/Code Cache", Dir),
            ("Library/Application Support/Cursor/Cache", Dir),
            ("Library/Application Support/Cursor/CachedData", Dir),
            ("Library/Application Support/Cursor/Code Cache", Dir),
        ],
    ),
    (
        (
            "discord-cache",
            "Discord Cache",
            "Image, code, and graphics caches. Keeps your session and local storage.",
        ),
        &[
            ("Library/Caches/com.hnc.Discord", Dir),
            ("Library/Application Support/discord/Cache", Dir),
            ("Library/Application Support/discord/Code Cache", Dir),
            ("Library/Application Support/discord/GPUCache", Dir),
        ],
    ),
    (
        (
            "desktop-app-caches",
            "Adobe, Docker Desktop, and Quick Look Caches",
            "App and thumbnail caches. Keeps documents and Docker images.",
        ),
        &[
            ("Library/Caches/Adobe", Dir),
            ("Library/Caches/com.docker.docker", Dir),
            ("Library/Caches/com.apple.QuickLook.thumbnailcache", Dir),
            ("Library/Caches/com.apple.QuickLookThumbnailing", Dir),
        ],
    ),
];

pub(super) fn slack_cache(path: &Path) -> bool {
    let name = path.file_name().unwrap_or_default().as_encoded_bytes();
    let bundle = b"com.tinyspeck.slackmacgap";
    name.eq_ignore_ascii_case(b"Slack")
        || (name
            .get(..bundle.len())
            .is_some_and(|s| s.eq_ignore_ascii_case(bundle))
            && matches!(name.get(bundle.len()), None | Some(b'.')))
}

const PROTECTED: &[&str] = &[
    "Library/Caches/Cleanup/DiskMap",
    "Library/Caches/com.spotify.client",
    "Library/Caches/ru.keepcoder.Telegram",
    "Library/Caches/com.apple.SpeechRecognitionCore",
    "Library/Caches/ms-playwright",
    "Library/Caches/Cypress",
    "Library/Caches/puppeteer",
    "Library/Caches/pypoetry/virtualenvs",
    "Library/Caches/JetBrains",
    "Library/Caches/ccache",
    "Library/Caches/deno",
];

// Reserve the same names on case-insensitive volumes; a shared prefix alone is not a match.
fn contains(root: &Path, path: &Path) -> bool {
    let root = root.as_os_str().as_encoded_bytes();
    let path = path.as_os_str().as_encoded_bytes();
    path.get(..root.len())
        .is_some_and(|p| p.eq_ignore_ascii_case(root))
        && matches!(path.get(root.len()), None | Some(b'/'))
}

pub(super) fn remaining(home: &Path, mut claimed: Vec<PathBuf>) -> Vec<PathBuf> {
    claimed.extend(PROTECTED.iter().map(|rule| home.join(rule)));
    let mut pending = Vec::new();
    collect(home, Path::new("Library/Caches/*"), Kind::Any, &mut pending);
    let mut paths = Vec::new();
    while let Some(path) = pending.pop() {
        if slack_cache(&path) || claimed.iter().any(|root| contains(root, &path)) {
            continue;
        }
        if claimed.iter().any(|root| contains(&path, root)) {
            collect(&path, Path::new("*"), Kind::Any, &mut pending);
        } else {
            paths.push(path);
        }
    }
    paths
}
