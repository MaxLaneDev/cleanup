use crate::i18n::tr;
use objc2_foundation::{
    NSCocoaErrorDomain, NSError, NSFileWriteNoPermissionError, NSPOSIXErrorDomain,
};
use std::{
    ffi::CString,
    fs::Metadata,
    io,
    os::unix::{ffi::OsStrExt, fs::MetadataExt},
    path::Path,
    process::Command,
};

pub(super) fn needs_write_access(path: &Path) -> io::Result<bool> {
    let path = CString::new(path.as_os_str().as_bytes())?;
    // access() checks the invoking user's permissions, including directory ACLs.
    if unsafe { libc::access(path.as_ptr(), libc::W_OK | libc::X_OK) } == 0 {
        return Ok(false);
    }
    let error = io::Error::last_os_error();
    if error.kind() == io::ErrorKind::PermissionDenied {
        Ok(true)
    } else {
        Err(error)
    }
}

pub(super) fn permission_denied(error: &NSError) -> bool {
    let domain = error.domain();
    // Both constants are immutable Foundation error-domain names.
    unsafe {
        (&*domain == NSCocoaErrorDomain && error.code() == NSFileWriteNoPermissionError)
            || (&*domain == NSPOSIXErrorDomain
                && matches!(error.code() as i32, libc::EACCES | libc::EPERM))
    }
}

// Only fixed operations run as administrator. Each record has six quoted arguments.
// Recheck the item in its physical parent after the system authentication dialog.
const BATCH: &str = r#"set -u
export LC_ALL=C
run_item() (
    case "$1" in
      /usr/bin/dscacheutil) exec /usr/bin/dscacheutil -flushcache ;;
      /usr/bin/killall) exec /usr/bin/killall -HUP mDNSResponder ;;
      /usr/sbin/purge) exec /usr/sbin/purge ;;
      delete|trash) ;;
      *) exit 1 ;;
    esac
    case "$3" in ''|.|..|*/*) exit 1 ;; esac
    if [ "$1" = trash ]; then
        cd -P -- "$5" || exit 1
        if [ "$PWD" != "$5" ] || [ "$(/usr/bin/stat -f '%Ud:%Ui:%Uu' .)" != "$6" ]; then
            echo 'The Trash has changed. Scan again.' >&2
            exit 1
        fi
    fi
    cd -P -- "$2" || exit 1
    item="./$3"
    if [ "$PWD" != "$2" ] || [ -L "$item" ] || [ "$(/usr/bin/stat -f '%Ud:%Ui:%.9Fc:%Uz' "$item")" != "$4" ]; then
        echo 'The item has changed. Scan again.' >&2
        exit 1
    fi
    if [ "$1" = delete ]; then
        exec /bin/rm -rx -- "$item"
    fi
    dest="$5/$3"
    n=1
    while [ -e "$dest" ] || [ -L "$dest" ]; do
        n=$((n + 1))
        dest="$5/$3 $n"
    done
    /bin/mv -hn "$item" "$dest" || exit 1
    [ ! -e "$item" ] && [ ! -L "$item" ]
)
while [ "$#" -ge 6 ]; do
    if reason=$(run_item "$1" "$2" "$3" "$4" "$5" "$6" 2>&1); then
        printf '+\n'
    else
        printf -- '-%s\n' "$(printf '%s' "$reason" | /usr/bin/tr '\r\n' '  ')"
    fi
    shift 6
done"#;

const AUTHORIZE: &str = r#"on run argv
    set parts to {"/bin/sh", "-c", quoted form of (item 1 of argv), "cleanup"}
    set promptText to item 2 of argv
    repeat with i from 3 to count of argv
        set end of parts to quoted form of (item i of argv)
    end repeat
    set AppleScript's text item delimiters to space
    set cmd to parts as text
    return do shell script cmd with prompt promptText with administrator privileges without altering line endings
end run"#;

pub(super) struct Action([String; 6]);

impl Action {
    pub(super) fn command(program: &'static str) -> Self {
        let mut args = <[String; 6]>::default();
        args[0] = program.into();
        Self(args)
    }

    pub(super) fn file(home: &Path, path: &Path, meta: &Metadata, trash: bool) -> io::Result<Self> {
        let mut args = <[String; 6]>::default();
        args[0] = if trash { "trash" } else { "delete" }.into();
        args[1] = text(path.parent().unwrap())?.into();
        args[2] = text(Path::new(path.file_name().unwrap()))?.into();
        args[3] = identity(meta);
        if trash {
            let uid = unsafe { libc::getuid() };
            let dir = match path
                .strip_prefix("/Volumes")
                .ok()
                .and_then(|p| p.iter().next())
            {
                Some(volume) => Path::new("/Volumes")
                    .join(volume)
                    .join(".Trashes")
                    .join(uid.to_string()),
                None => home.join(".Trash"),
            };
            let dest = super::files::checked_metadata(&dir)?;
            if !dest.is_dir()
                || dest.uid() != uid
                || dest.dev() != meta.dev()
                || dir.starts_with(path)
                || path.starts_with(&dir)
            {
                return Err(io::Error::other(tr(
                    "Your Trash is unavailable on this volume",
                )));
            }
            args[4] = text(&dir)?.into();
            args[5] = format!("{}:{}:{}", dest.dev(), dest.ino(), uid);
        }
        Ok(Self(args))
    }
}

pub(super) fn authorize(actions: &[Action]) -> io::Result<Vec<io::Result<()>>> {
    request(AUTHORIZE, actions)
}

fn request(script: &str, actions: &[Action]) -> io::Result<Vec<io::Result<()>>> {
    let output = Command::new("/usr/bin/osascript")
        .args([
            "-e",
            script,
            BATCH,
            tr("Cleanup needs administrator privileges for the selected protected actions."),
        ])
        .args(actions.iter().flat_map(|action| &action.0))
        .output()?;
    if !output.status.success() {
        let message = String::from_utf8_lossy(&output.stderr);
        let message = message.trim();
        if message.ends_with("(-128)") {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                tr("The request was canceled."),
            ));
        }
        return Err(io::Error::other(message.to_owned()));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut lines = text.lines();
    Ok(actions
        .iter()
        .map(|_| match lines.next() {
            Some("+") => Ok(()),
            Some(reason) if reason.starts_with('-') && reason.len() > 1 => {
                let reason = match &reason[1..] {
                    "The Trash has changed. Scan again." => {
                        tr("The Trash has changed. Scan again.")
                    }
                    "The item has changed. Scan again." => tr("The item has changed. Scan again."),
                    reason => reason,
                };
                Err(io::Error::other(reason.to_owned()))
            }
            _ => Err(io::Error::other(tr("macOS didn't confirm the action"))),
        })
        .collect())
}

fn text(path: &Path) -> io::Result<&str> {
    path.to_str()
        .ok_or_else(|| io::Error::other(tr("macOS can't represent this path")))
}

fn identity(meta: &Metadata) -> String {
    // BSD stat prints the timespec directly; f64 would lose low nanoseconds.
    format!(
        "{}:{}:{}.{:09}:{}",
        meta.dev(),
        meta.ino(),
        meta.ctime(),
        meta.ctime_nsec(),
        meta.len()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::symlink};

    #[test]
    fn cancellation_stops_a_batch_and_write_checks_use_the_parent_directory() {
        let temp = tempfile::tempdir().unwrap();
        let parent = temp.path();
        assert!(!needs_write_access(parent).unwrap());
        if unsafe { libc::geteuid() } != 0 {
            use std::os::unix::fs::PermissionsExt;
            let permissions = parent.metadata().unwrap().permissions();
            fs::set_permissions(parent, fs::Permissions::from_mode(0o500)).unwrap();
            let needs_admin = needs_write_access(parent);
            fs::set_permissions(parent, permissions).unwrap();
            assert!(needs_admin.unwrap());
        }
        let error = request("error number -128", &[]).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::Interrupted);
        assert_eq!(error.to_string(), tr("The request was canceled."));
    }

    #[test]
    fn guarded_removal_rejects_replacement_and_symlinks_without_elevation() {
        let temp = tempfile::tempdir().unwrap();
        let parent = temp.path().canonicalize().unwrap();
        let name = "-résumé ' $(echo test)";
        let item = parent.join(name);
        fs::write(&item, b"before").unwrap();
        let expected = Action::file(&parent, &item, &item.metadata().unwrap(), false).unwrap();
        let run = |action: &Action| {
            Command::new("/bin/sh")
                .args(["-c", BATCH, "cleanup"])
                .args(&action.0)
                .output()
                .unwrap()
                .stdout
        };
        let original = parent.join("keep");
        fs::rename(&item, &original).unwrap();
        symlink(&original, &item).unwrap();
        assert!(run(&expected).starts_with(b"-"));
        fs::remove_file(&item).unwrap();
        fs::create_dir(&item).unwrap();
        symlink(&original, item.join("link")).unwrap();
        assert!(run(&expected).starts_with(b"-"));
        let approved = Action::file(&parent, &item, &item.metadata().unwrap(), false).unwrap();
        assert_eq!(run(&approved), b"+\n");
        assert!(!item.exists());
        assert_eq!(fs::read(original).unwrap(), b"before");
    }

    #[test]
    fn one_unprivileged_batch_handles_quoted_paths_collisions_and_per_item_failures() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        fs::create_dir(home.join(".Trash")).unwrap();
        let name = "-it's a café $(false) \n cache";
        let item = home.join(name);
        let keep = home.join(".Trash").join(name);
        let stale = home.join("changed");
        let delete = home.join("delete");
        for file in [&item, &stale, &delete] {
            fs::write(file, "sample").unwrap();
        }
        fs::write(&keep, "original").unwrap();
        let action = |path: &Path, trash| {
            Action::file(&home, path, &path.metadata().unwrap(), trash).unwrap()
        };
        let actions = [
            action(&item, true),
            action(&stale, false),
            action(&delete, false),
        ];
        fs::write(&stale, "changed").unwrap();
        let script = AUTHORIZE.replace("with administrator privileges", "");
        assert!(!script.contains("administrator privileges"));
        let results = request(&script, &actions).unwrap();
        assert!(results[0].is_ok(), "{results:?}");
        assert_eq!(
            results[1].as_ref().unwrap_err().to_string(),
            tr("The item has changed. Scan again.")
        );
        assert!(results[2].is_ok());
        assert_eq!(fs::read(keep).unwrap(), b"original");
        assert_eq!(
            fs::read(home.join(".Trash").join(format!("{name} 2"))).unwrap(),
            b"sample"
        );
        assert_eq!(fs::read(stale).unwrap(), b"changed");
        assert!(!item.exists() && !delete.exists());
    }
}
