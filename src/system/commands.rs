use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command as Process;

use super::{Label, docker};
use crate::i18n::tr;

#[derive(Clone, Copy, Debug)]
pub enum Command {
    EraseSimulators,
    ComposerCache,
    BrewCleanup,
    BrewRepair,
    GemCleanup,
    DockerPrune,
    NpmCache,
    YarnCache,
    PodCache,
    FlushDns,
    ReloadMdns,
    Purge,
}

const TOOL_PATH: &str = "/opt/homebrew/bin:/opt/homebrew/sbin:/usr/local/bin:/usr/local/sbin:/opt/local/bin:/usr/bin:/bin:/usr/sbin:/sbin";

impl Command {
    pub fn admin(self) -> Option<&'static str> {
        match self {
            Self::FlushDns => Some("/usr/bin/dscacheutil"),
            Self::ReloadMdns => Some("/usr/bin/killall"),
            Self::Purge => Some("/usr/sbin/purge"),
            _ => None,
        }
    }

    fn invocation(self) -> Option<(PathBuf, &'static [&'static str])> {
        let (program, args): (&str, &[&str]) = match self {
            Self::EraseSimulators if executable(&developer_dir().join("usr/bin/simctl")) => {
                ("/usr/bin/xcrun", &["simctl", "erase", "all"])
            }
            Self::ComposerCache => ("composer", &["clearcache"]),
            Self::BrewCleanup => ("brew", &["cleanup", "-s"]),
            Self::BrewRepair => ("brew", &["tap", "--repair"]),
            Self::GemCleanup => ("gem", &["cleanup"]),
            Self::DockerPrune => ("docker", &["system", "prune", "-af"]),
            Self::NpmCache => ("npm", &["cache", "clean", "--force"]),
            Self::YarnCache => ("yarn", &["cache", "clean"]),
            Self::PodCache => ("pod", &["cache", "clean", "--all"]),
            _ => return None,
        };
        let binary = if Path::new(program).is_absolute() {
            let path = PathBuf::from(program);
            executable(&path).then_some(path)
        } else {
            find_tool(Path::new("/"), program).or_else(|| {
                if program != "docker" {
                    return None;
                }
                let path = Path::new(docker::APP).join("Contents/Resources/bin/docker");
                executable(&path).then_some(path)
            })
        }?;
        Some((binary, args))
    }

    pub(super) fn is_available(self) -> bool {
        self.admin().map_or_else(
            || self.invocation().is_some(),
            |path| executable(Path::new(path)),
        )
    }

    pub fn run(self) -> std::io::Result<()> {
        let (binary, args) = self
            .invocation()
            .ok_or_else(|| std::io::Error::other(tr("The tool isn't installed.")))?;
        self.run_tool(&binary, args)
    }

    fn run_tool(self, binary: &Path, args: &[&str]) -> std::io::Result<()> {
        if matches!(self, Self::EraseSimulators) {
            self.invoke(binary, &["simctl", "shutdown", "all"])?;
        }
        self.invoke(binary, args)
    }

    fn invoke(self, binary: &Path, args: &[&str]) -> std::io::Result<()> {
        let mut process = Process::new(binary);
        if matches!(self, Self::DockerPrune) {
            docker::connect(&mut process)?;
        }
        let output = process
            .args(args)
            .env("PATH", TOOL_PATH)
            .env("HOMEBREW_NO_AUTO_UPDATE", "1")
            .env_remove("HOMEBREW_CACHE")
            .env("DEVELOPER_DIR", developer_dir())
            .env_remove("DOCKER_CONTEXT")
            .current_dir("/")
            .output()
            .map_err(|error| {
                std::io::Error::new(error.kind(), format!("{}: {error}", binary.display()))
            })?;
        if output.status.success() {
            return Ok(());
        }
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let message = if stderr.trim().is_empty() {
            stdout.trim()
        } else {
            stderr.trim()
        };
        if message.is_empty() {
            Err(std::io::Error::other(format!(
                "{}: {}",
                binary.display(),
                output.status
            )))
        } else {
            Err(std::io::Error::other(format!(
                "{}: {message}",
                binary.display()
            )))
        }
    }
}

pub(super) fn find_tool(root: &Path, name: &str) -> Option<PathBuf> {
    TOOL_PATH
        .split(':')
        .map(|dir| root.join(dir.trim_start_matches('/')).join(name))
        .find(|path| executable(path))
}

pub(super) fn executable(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
}

fn developer_dir() -> PathBuf {
    fs::read_link("/var/db/xcode_select_link")
        .ok()
        .filter(|path| path.is_absolute() && executable(&path.join("usr/bin/simctl")))
        .unwrap_or_else(|| PathBuf::from("/Applications/Xcode.app/Contents/Developer"))
}

pub(super) const COMMANDS: &[(Command, Label)] = &[
    (
        Command::EraseSimulators,
        (
            "erase-simulators",
            "Reset Simulators",
            "Quits Simulator, shuts down all simulated devices, and permanently erases their apps and data.",
        ),
    ),
    (
        Command::ComposerCache,
        (
            "composer-cache-command",
            "Composer Cache (Command)",
            "composer clearcache: Permanently deletes the Composer cache without moving it to Trash.",
        ),
    ),
    (
        Command::BrewCleanup,
        (
            "brew-cleanup",
            "Homebrew Cleanup",
            "brew cleanup -s: Permanently deletes old versions, downloads, and stale lock files. Does not update software.",
        ),
    ),
    (
        Command::BrewRepair,
        (
            "brew-repair",
            "Repair Homebrew Links",
            "brew tap --repair: Recreates tap links and may overwrite existing links. Does not update software.",
        ),
    ),
    (
        Command::GemCleanup,
        (
            "gem-cleanup",
            "Old Gem Versions",
            "gem cleanup: Permanently deletes old gem versions from the current GEM_HOME.",
        ),
    ),
    (
        Command::DockerPrune,
        (
            "docker-prune",
            "Docker Cleanup",
            "Starts Docker Desktop if needed. Removes stopped containers, unused networks and images, and build cache. Keeps volumes.",
        ),
    ),
    (
        Command::NpmCache,
        (
            "npm-cache-command",
            "npm Cache (Command)",
            "npm cache clean --force: Permanently clears the npm cache without moving it to Trash.",
        ),
    ),
    (
        Command::YarnCache,
        (
            "yarn-cache-command",
            "Yarn Cache (Command)",
            "yarn cache clean: Permanently clears the Yarn cache without moving it to Trash.",
        ),
    ),
    (
        Command::PodCache,
        (
            "pod-cache-command",
            "CocoaPods Cache (Command)",
            "pod cache clean --all: Permanently clears the entire CocoaPods cache without moving it to Trash.",
        ),
    ),
    (
        Command::FlushDns,
        (
            "flush-dns",
            "Flush DNS Cache",
            "dscacheutil -flushcache: Clears the system cache. Requires administrator privileges. No files are deleted.",
        ),
    ),
    (
        Command::ReloadMdns,
        (
            "reload-mdns",
            "Flush mDNS Cache",
            "killall -HUP mDNSResponder: Clears the mDNSResponder cache. Requires administrator privileges. No files are deleted.",
        ),
    ),
    (
        Command::Purge,
        (
            "purge",
            "Clear Memory Cache",
            "purge: Clears the disk cache in memory and may temporarily slow down your Mac. Requires administrator privileges. No files are deleted.",
        ),
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_shutdown_preserves_simulators_and_a_retry_erases_only_after_shutdown() {
        let dir = tempfile::tempdir().unwrap();
        let tool = dir.path().join("xcrun");
        fs::write(
            &tool,
            r#"#!/bin/sh
cd "$(dirname "$0")" || exit 1
case "$*" in
    "simctl shutdown all") test ! -f blocked && touch stopped ;;
    "simctl erase all") rm data && test -f stopped ;;
    *) exit 2 ;;
esac
"#,
        )
        .unwrap();
        fs::set_permissions(&tool, fs::Permissions::from_mode(0o700)).unwrap();
        let data = dir.path().join("data");
        let blocked = dir.path().join("blocked");
        fs::write(&data, b"keep").unwrap();
        fs::write(&blocked, []).unwrap();
        let reset = || Command::EraseSimulators.run_tool(&tool, &["simctl", "erase", "all"]);
        assert!(reset().is_err());
        assert_eq!(fs::read(&data).unwrap(), b"keep");
        fs::remove_file(blocked).unwrap();
        reset().unwrap();
        assert!(!data.exists());
    }
}
