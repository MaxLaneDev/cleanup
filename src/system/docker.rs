use std::{
    ffi::OsString,
    io::{self, Read, Write},
    os::unix::net::UnixStream,
    path::Path,
    process::Command,
    thread,
    time::{Duration, Instant},
};

use crate::i18n::tr;

pub(super) const APP: &str = "/Applications/Docker.app";

// A socket may exist long before Desktop is ready to handle a prune.
fn ping(socket: &Path) -> bool {
    let Ok(mut stream) = UnixStream::connect(socket) else {
        return false;
    };
    let timeout = Some(Duration::from_secs(1));
    let mut reply = Vec::new();
    stream.set_read_timeout(timeout).is_ok()
        && stream.set_write_timeout(timeout).is_ok()
        && stream
            .write_all(b"HEAD /_ping HTTP/1.0\r\nHost: localhost\r\nConnection: close\r\n\r\n")
            .is_ok()
        && stream.take(8192).read_to_end(&mut reply).is_ok()
        && reply.ends_with(b"\r\n\r\n")
        && (reply.starts_with(b"HTTP/1.0 200 ") || reply.starts_with(b"HTTP/1.1 200 "))
}

fn ready_socket<'a>(
    sockets: [&'a Path; 2],
    timeout: Duration,
    launch: impl FnOnce() -> io::Result<()>,
) -> io::Result<&'a Path> {
    let ready = || sockets.into_iter().find(|socket| ping(socket));
    if let Some(socket) = ready() {
        return Ok(socket);
    }
    launch()?;
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if let Some(socket) = ready() {
            return Ok(socket);
        }
        thread::sleep(Duration::from_millis(500));
    }
    Err(io::Error::new(
        io::ErrorKind::TimedOut,
        tr("Docker Desktop isn't ready. Check its window and try cleaning again."),
    ))
}

pub(super) fn connect(process: &mut Command) -> io::Result<()> {
    let home =
        std::env::home_dir().ok_or_else(|| io::Error::other(tr("Home folder unavailable.")))?;
    let desktop = home.join(".docker/run/docker.sock");
    let socket = ready_socket(
        [Path::new("/var/run/docker.sock"), &desktop],
        Duration::from_secs(90),
        || {
            let app = Path::new(APP);
            if !app.is_dir() {
                return Err(io::Error::other(tr(
                    "Local Docker isn't running, and Docker Desktop isn't installed.",
                )));
            }
            let status = Command::new("/usr/bin/open").arg("-g").arg(app).status()?;
            if !status.success() {
                return Err(io::Error::other(tr("Couldn't open Docker Desktop.")));
            }
            Ok(())
        },
    )?;
    let mut host = OsString::from("unix://");
    host.push(socket);
    process
        .arg("--host")
        .arg(host)
        .env_remove("DOCKER_HOST")
        .env_remove("DOCKER_TLS")
        .env_remove("DOCKER_TLS_VERIFY");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;

    #[test]
    fn launches_only_if_needed_and_waits_for_a_local_engine() {
        let dir = tempfile::tempdir_in("/private/tmp").unwrap();
        let socket = dir.path().join("desktop.sock");
        let other = dir.path().join("other.sock");
        let sockets = [other.as_path(), socket.as_path()];
        thread::scope(|scope| {
            let found = ready_socket(sockets, Duration::from_secs(5), || {
                let listener = UnixListener::bind(&socket)?;
                scope.spawn(move || {
                    for status in ["503 Starting", "200 OK", "200 OK"] {
                        let (mut client, _) = listener.accept().unwrap();
                        let mut request = Vec::new();
                        let mut byte = [0];
                        while !request.ends_with(b"\r\n\r\n") {
                            client.read_exact(&mut byte).unwrap();
                            request.push(byte[0]);
                        }
                        assert!(request.starts_with(b"HEAD /_ping "));
                        write!(client, "HTTP/1.1 {status}\r\n\r\n").unwrap();
                    }
                });
                Ok(())
            })
            .unwrap();
            assert_eq!(found, socket);
            assert_eq!(
                ready_socket(sockets, Duration::ZERO, || panic!("already running")).unwrap(),
                socket
            );
        });
        assert_eq!(
            ready_socket(sockets, Duration::ZERO, || Ok(()))
                .unwrap_err()
                .kind(),
            io::ErrorKind::TimedOut
        );
        assert_eq!(
            ready_socket(sockets, Duration::ZERO, || Err(
                io::ErrorKind::NotFound.into()
            ))
            .unwrap_err()
            .kind(),
            io::ErrorKind::NotFound
        );
    }
}
