//! wlshare: a VNC server for wlroots-based Wayland compositors that tells the
//! zDesk gateway what pixel density its framebuffer is drawn at.
//!
//! Two halves. One thread owns the Wayland connection and everything on it —
//! capture, outputs, input, clipboard — and runs a calloop that also polls a
//! command channel ([`compositor`]). The tokio runtime accepts clients and runs
//! one task per connection ([`session`]). They share the framebuffer and a few
//! channels ([`shared`]), and every protocol byte comes from [`rfb`], the
//! private extensions' from `wlshare-proto` under it. A client that enables audio gets a PipeWire capture thread of its
//! own for as long as it listens ([`audio`]), and a client that plugs a camera
//! gets a PipeWire video source, decoded by libavcodec, for as long as it is
//! plugged ([`camera`], [`decode`]); a client that plugs a microphone gets a
//! PipeWire audio source the same way ([`microphone`]). Whether the desktop is
//! held is told on a socket to whoever connects ([`state`]), and `wlshare watch`
//! is a process of its own that follows it and runs a command for a desktop
//! that is held and one for a desktop that is free ([`watch`]).

mod audio;
mod auth;
mod camera;
mod capture;
mod clipboard;
mod compositor;
mod config;
mod cursor;
mod decode;
mod framebuffer;
mod h264;
mod input;
mod microphone;
mod outputs;
mod pam;
mod rfb;
mod session;
mod shared;
mod state;
mod sway;
mod vp9;
mod walk;
mod watch;
// The capture file, which the daemon writes and the tools in `examples/` read
// back: the reading half is theirs.
#[allow(dead_code)]
mod wlcap;

use std::path::PathBuf;
use std::sync::Arc;

use crate::rfb::rsa_aes::ServerKey;
use anyhow::Context as _;
use clap::{CommandFactory as _, FromArgMatches as _, Parser};
use log::{error, info};

use crate::auth::Login;
use crate::session::{RsaAes, Security};

// jemalloc rather than glibc's malloc, as in the zDesk gateway. Sessions
// encode on tokio's worker threads, start and stop their audio, camera and
// microphone on its blocking pool, and each of those gets a PipeWire thread of
// its own for as long as it lasts; glibc gives each allocating thread an arena
// that keeps what it frees, and the gateway's footprint grew with every
// session on it.
#[global_allocator]
static ALLOCATOR: tikv_jemallocator::Jemalloc = tikv_jemallocator::Jemalloc;

#[derive(Parser, Debug)]
#[command(
    name = "wlshare",
    version,
    about = "A VNC server for wlroots-based Wayland compositors, with pixel density on the wire"
)]
struct Args {
    #[command(subcommand)]
    command: Option<Command>,
    /// The configuration file (default: $XDG_CONFIG_HOME/wlshare/config.toml).
    #[arg(short, long)]
    config: Option<PathBuf>,
    /// Listen on this address instead of the configured one.
    #[arg(long)]
    listen: Option<std::net::SocketAddr>,
    /// Write what every video stream is handed into this directory, losslessly:
    /// each session's frames as a capture file (`wlcap`), one
    /// `<unix millis>-client<id>.wlcap` per session, for an encoder to be
    /// run again on. Uncompressed and large: run `zstd` on them afterwards.
    /// For a daemon run by hand: a systemd unit that names it is refused.
    #[arg(long, value_name = "DIR")]
    capture_frames: Option<PathBuf>,
}

#[derive(clap::Subcommand, Debug)]
enum Command {
    /// Hash a password for the `hash` field of the `[password]` table, and
    /// print it. The password is read from the terminal without echo, or from
    /// standard input when that is not a terminal.
    HashPassword,
    /// Follow the daemon's state socket and keep the session at what it says:
    /// one command for a desktop a client is on, one for a desktop nobody is
    /// on, the daemon having gone included. The first to run is the one for
    /// where the desktop stands when this starts, so both must be safe to run
    /// twice.
    Watch(watch::Watch),
}

fn main() -> anyhow::Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    // The release and the protocol version of the private extensions it speaks,
    // which is what a gateway must match ([`wlshare_proto::version`]).
    let version = format!(
        "{} (wlshare protocol {})",
        env!("CARGO_PKG_VERSION"),
        wlshare_proto::PROTOCOL_VERSION
    );
    let args = Args::from_arg_matches(&Args::command().version(&*version.leak()).get_matches())
        .unwrap_or_else(|e| e.exit());
    let path = args.config.unwrap_or_else(config::default_path);
    let watch = match args.command {
        Some(Command::HashPassword) => return hash_password(),
        Some(Command::Watch(watch)) => Some(watch),
        None => None,
    };
    let mut config = if path.exists() {
        config::Config::load(&path)?
    } else {
        info!("no configuration at {}; using defaults", path.display());
        toml::from_str("").context("default configuration")?
    };
    if let Some(watch) = watch {
        return follow(&config, &path, watch);
    }
    if let Some(listen) = args.listen {
        config.listen = listen;
    }
    if let Some(dir) = &args.capture_frames {
        refuse_capture_as_a_service()?;
        std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        info!(
            "capturing what every video stream is handed into {}",
            dir.display()
        );
    }
    let security = security(&config, &path)?;
    // libavcodec's own log, on stderr, at warnings, as libx264's is
    // (`h264/x264.rs`): below them the camera's decoder says nothing an
    // operator acts on.
    // SAFETY: a store of the level, before any thread uses libavcodec.
    unsafe { ffmpeg_sys_next::av_log_set_level(ffmpeg_sys_next::AV_LOG_WARNING) };
    let agent = enc_agent(&config, &path)?;
    let h264 = Arc::new(h264::Encoder::find(config.hardware_h264, agent)?);

    // The compositor thread comes up first and hands back what it learned about
    // the output, so ServerInit can name a size before the first frame.
    let (compositor, shared) = compositor::start(&config)?;

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let result = runtime.block_on(serve(
        config,
        args.capture_frames,
        security,
        h264,
        shared.clone(),
        compositor,
    ));
    if let Err(e) = &result {
        error!("{e:#}");
    }
    result
}

/// The encoding agent the configuration names, with its key read: only where
/// `hardware_h264` is on, which is where the agent is asked for anything. Off,
/// the `[enc_agent]` table is not used and its key not read, so one that is
/// missing or short stops no daemon that would never have used it.
fn enc_agent(
    config: &config::Config,
    config_path: &std::path::Path,
) -> anyhow::Result<Option<wlshare_core::agent::client::Agent>> {
    use wlshare_core::agent::{client::Agent, link::read_key};
    let Some(agent) = &config.enc_agent else {
        return Ok(None);
    };
    if !config.hardware_h264 {
        info!(
            "hardware_h264 is off: the [enc_agent] table is not used, and the agent at {} not asked",
            agent.address
        );
        return Ok(None);
    }
    let key = read_key(&agent.key_file(config_path)).context("the [enc_agent] table's key")?;
    let mut lent = Agent::new(agent.address.clone(), key);
    if let Some(path) = &agent.shared_memory {
        let region = wlshare_core::agent::shared::Region::open(path)
            .context("the [enc_agent] table's shared memory")?;
        info!(
            "the encoding agent's pictures in {} MiB of memory shared with it, {}",
            region.len() >> 20,
            path.display()
        );
        lent = lent.sharing(region);
    }
    if agent.compress {
        // A picture in the shared memory is not sent, and so not packed.
        if agent.shared_memory.is_some() {
            info!(
                "the encoding agent's pictures packed on their way to it, a stream's that the shared memory has no room for: none that is in it"
            );
        } else {
            info!("the encoding agent's pictures packed on their way to it");
        }
        lent = lent.packing();
    }
    Ok(Some(lent))
}

/// A capture is a run somebody started by hand and will stop: it writes every
/// frame of every session to disk, tens of megabytes apiece, and removes
/// nothing. So the flag is on the command line alone, with no key in the
/// configuration, and a command line systemd runs is not one somebody typed:
/// a unit that has been given the flag would fill a disk at every login. A
/// service manager says which process it started in `SYSTEMD_EXEC_PID`, so a
/// daemon run from a terminal inside a session systemd started is not taken
/// for one.
fn refuse_capture_as_a_service() -> anyhow::Result<()> {
    let started_by_systemd = std::env::var("SYSTEMD_EXEC_PID")
        .is_ok_and(|pid| is_this_process(&pid, std::process::id()));
    anyhow::ensure!(
        !started_by_systemd,
        "--capture-frames is for a daemon run by hand, and this one was started by systemd: take it out of the unit"
    );
    Ok(())
}

/// Whether `pid`, as an environment has it, names the process `own`.
fn is_this_process(pid: &str, own: u32) -> bool {
    pid.parse() == Ok(own)
}

/// `wlshare watch`: follow the state socket the configuration names until
/// interrupted or terminated.
fn follow(
    config: &config::Config,
    config_path: &std::path::Path,
    watch: watch::Watch,
) -> anyhow::Result<()> {
    watch.validate()?;
    let socket = config
        .state_socket
        .as_deref()
        .with_context(|| format!("{} names no state_socket to follow", config_path.display()))?;
    let socket = state::path(socket)?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        let mut terminated =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
                .context("handling SIGTERM")?;
        // Not known until the daemon has said, or has turned out not to be there.
        let (held, desktop) = tokio::sync::watch::channel(None);
        let following = tokio::spawn(state::follow(socket, held));
        let (stop, stopped) = tokio::sync::oneshot::channel();
        let watching = tokio::spawn(watch::run(desktop, watch, stopped));
        tokio::select! {
            _ = tokio::signal::ctrl_c() => info!("interrupted"),
            _ = terminated.recv() => info!("terminated"),
        }
        // A session the watcher left held is freed before it goes.
        let _ = stop.send(());
        watching.await.context("the watcher")?;
        following.abort();
        Ok(())
    })
}

/// What the configuration says about who may connect: the login one of the two
/// tables asks for, with the RSA-AES key that carries it loaded — or generated
/// and written, on a first start. Neither table means no authentication at all,
/// and the offer says so.
fn security(config: &config::Config, config_path: &std::path::Path) -> anyhow::Result<Security> {
    let login = match (&config.pam, &config.password) {
        (Some(pam), _) => Some(Login::Pam {
            service: pam.service.clone(),
            account: pam::process_user()?,
        }),
        (None, Some(password)) => {
            auth::check_hash(&password.hash).context("the [password] table's hash")?;
            Some(Login::Password {
                hash: password.hash.clone(),
            })
        }
        (None, None) => None,
    };
    let Some(login) = login else {
        info!(
            "no [pam] or [password] table: accepting clients without authentication, in the clear"
        );
        return Ok(Security::default());
    };
    let key = server_key(
        config
            .rsa_key_file(config_path)
            .expect("a login is configured"),
    )?;
    let (bits, fingerprint) = (key.bits(), key.fingerprint());
    match &login {
        Login::Pam { service, account } => info!(
            "RSA-AES with PAM service {service:?}: the login is {account:?}'s; server key {bits} bits, fingerprint {fingerprint}"
        ),
        Login::Password { .. } => info!(
            "RSA-AES with the configured password, which names no account; server key {bits} bits, fingerprint {fingerprint}"
        ),
    }
    Ok(Security {
        rsa_aes: Some(RsaAes {
            key: Arc::new(key),
            login,
        }),
    })
}

/// The server's RSA key from `key_path`, generated there on a first start.
fn server_key(key_path: std::path::PathBuf) -> anyhow::Result<ServerKey> {
    let key = match std::fs::read_to_string(&key_path) {
        Ok(pem) => ServerKey::from_pem(&pem)
            .with_context(|| format!("{} is not a PKCS#8 PEM RSA key", key_path.display()))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            info!(
                "generating a {}-bit RSA key into {}",
                crate::rfb::rsa_aes::SERVER_KEY_BITS,
                key_path.display()
            );
            let key = ServerKey::generate().context("generating the RSA key")?;
            if let Some(dir) = key_path.parent() {
                std::fs::create_dir_all(dir)
                    .with_context(|| format!("creating {}", dir.display()))?;
            }
            write_private(
                &key_path,
                key.to_pem().context("encoding the RSA key")?.as_bytes(),
            )?;
            key
        }
        Err(e) => return Err(e).with_context(|| format!("reading {}", key_path.display())),
    };
    Ok(key)
}

/// `wlshare hash-password`: read a password and print the PHC string the
/// `[password]` table wants. Asked twice at a terminal, where a typo would
/// otherwise become a password nobody knows; once from a pipe, which has no one
/// to ask.
fn hash_password() -> anyhow::Result<()> {
    let interactive = unsafe { libc::isatty(libc::STDIN_FILENO) } == 1;
    let password = read_password("Password: ", interactive)?;
    if interactive {
        anyhow::ensure!(
            password == read_password("Again: ", interactive)?,
            "the two passwords differ"
        );
    }
    println!("{}", auth::hash_password(&password)?);
    Ok(())
}

/// One line of standard input, without echoing it when that is a terminal. The
/// prompt goes to standard error, so the hash alone is what a pipe collects.
fn read_password(prompt: &str, interactive: bool) -> anyhow::Result<String> {
    use std::io::{BufRead as _, Write as _};
    let mut line = String::new();
    let read = if interactive {
        eprint!("{prompt}");
        std::io::stderr().flush()?;
        let _echo_off = EchoOff::new()?;
        let read = std::io::stdin().lock().read_line(&mut line);
        eprintln!();
        read
    } else {
        std::io::stdin().lock().read_line(&mut line)
    };
    read.context("reading the password")?;
    Ok(line.trim_end_matches(['\n', '\r']).to_owned())
}

/// Echo off on the terminal for as long as this lives, and the settings back as
/// they were when it does not — an error on the way included.
struct EchoOff(libc::termios);

impl EchoOff {
    fn new() -> anyhow::Result<Self> {
        // SAFETY: both calls take a termios this function owns, and the file
        // descriptor is the process's own standard input.
        unsafe {
            let mut term: libc::termios = std::mem::zeroed();
            anyhow::ensure!(
                libc::tcgetattr(libc::STDIN_FILENO, &mut term) == 0,
                "tcgetattr: {}",
                std::io::Error::last_os_error()
            );
            let saved = term;
            term.c_lflag &= !libc::ECHO;
            anyhow::ensure!(
                libc::tcsetattr(libc::STDIN_FILENO, libc::TCSAFLUSH, &term) == 0,
                "tcsetattr: {}",
                std::io::Error::last_os_error()
            );
            Ok(Self(saved))
        }
    }
}

impl Drop for EchoOff {
    fn drop(&mut self) {
        // SAFETY: the termios is the one tcgetattr filled, and restoring it
        // cannot fail in a way this can answer.
        unsafe {
            libc::tcsetattr(libc::STDIN_FILENO, libc::TCSAFLUSH, &self.0);
        }
    }
}

/// Write a file only its owner can read, created fresh.
fn write_private(path: &std::path::Path, contents: &[u8]) -> anyhow::Result<()> {
    use std::io::Write as _;
    use std::os::unix::fs::OpenOptionsExt as _;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .with_context(|| format!("creating {}", path.display()))?;
    file.write_all(contents)
        .with_context(|| format!("writing {}", path.display()))
}

async fn serve(
    config: config::Config,
    capture_frames: Option<PathBuf>,
    security: Security,
    h264: Arc<h264::Encoder>,
    shared: Arc<shared::Shared>,
    mut compositor: compositor::Handle,
) -> anyhow::Result<()> {
    let listener = tokio::net::TcpListener::bind(config.listen)
        .await
        .with_context(|| format!("listening on {}", config.listen))?;
    info!(
        "listening on {}, wlshare protocol {}",
        config.listen,
        wlshare_proto::PROTOCOL_VERSION
    );
    // Removed with the daemon, when the daemon gets to: a follower reads the
    // closed socket and not the file.
    let _state = match &config.state_socket {
        Some(socket) => {
            let socket = state::path(socket)?;
            let (followers, bound) = state::bind(&socket)?;
            info!(
                "telling whether the desktop is held on {}",
                socket.display()
            );
            tokio::spawn(state::serve(followers, shared.clone()));
            Some(bound)
        }
        None => None,
    };
    // What systemd stops a unit with; without a handler it ends the process
    // where it stands, the socket's file left behind.
    let mut terminated = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        .context("handling SIGTERM")?;
    let session_config = Arc::new(session::SessionConfig {
        security,
        name: config.name.clone(),
        capture: std::time::Duration::from_secs_f64(1.0 / f64::from(config.max_fps)),
        handshake_timeout: std::time::Duration::from_secs(config.handshake_timeout_secs),
        output: config.output.clone(),
        output_wait: std::time::Duration::from_secs(config.output_wait_secs),
        capture_frames,
        h264,
        motion_debug: config.motion_debug,
    });
    loop {
        tokio::select! {
            accepted = listener.accept() => {
                let (socket, peer) = match accepted.context("accepting a client") {
                    Ok(accepted) => accepted,
                    Err(e) => break Err(e),
                };
                let id = shared.next_client();
                info!("client {} connected from {peer}", id.0);
                let shared = shared.clone();
                let session_config = session_config.clone();
                tokio::spawn(async move {
                    if let Err(e) = session::run(id, socket, shared.clone(), session_config).await {
                        info!("client {}: {e:#}", id.0);
                    }
                    shared.command(shared::Command::ClientLeft(id));
                    info!("client {} disconnected", id.0);
                });
            }
            result = compositor.exited() => {
                break match result {
                    Ok(()) => Err(anyhow::anyhow!("the compositor connection closed")),
                    Err(e) => Err(e),
                };
            }
            _ = tokio::signal::ctrl_c() => {
                info!("interrupted");
                break Ok(());
            }
            _ = terminated.recv() => {
                info!("terminated");
                break Ok(());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only the process systemd itself started is a service's: a shell under
    /// it inherits the variable and has another id.
    #[test]
    fn a_capture_is_refused_only_to_the_process_systemd_started() {
        assert!(is_this_process("4242", 4242));
        assert!(!is_this_process("4242", 4243));
        assert!(!is_this_process("", 4242));
        assert!(!is_this_process("systemd", 4242));
    }

    /// An agent's key is read where the agent is used, and a key that is not
    /// there stops that daemon; with `hardware_h264` off it is not read, and
    /// the daemon has no agent.
    #[test]
    fn an_agents_key_is_read_only_with_hardware_h264_on() {
        let dir = std::env::temp_dir().join(format!("wlshare-enc-agent-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        let config = |hardware: bool| -> config::Config {
            toml::from_str(&format!(
                "hardware_h264 = {hardware}\n[enc_agent]\naddress = \"192.0.2.1:5990\"\n"
            ))
            .unwrap()
        };
        assert!(enc_agent(&config(false), &path).unwrap().is_none());
        let why = format!("{:#}", enc_agent(&config(true), &path).unwrap_err());
        assert!(why.contains("[enc_agent]"), "{why}");

        std::fs::write(dir.join("enc_agent.key"), format!("{}\n", "5a".repeat(32))).unwrap();
        assert!(enc_agent(&config(false), &path).unwrap().is_none());
        let agent = enc_agent(&config(true), &path).unwrap().expect("an agent");
        assert_eq!(agent.address(), "192.0.2.1:5990");
        assert!(!agent.packs());
        let packing: config::Config =
            toml::from_str("[enc_agent]\naddress = \"192.0.2.1:5990\"\ncompress = true\n").unwrap();
        let agent = enc_agent(&packing, &path).unwrap().expect("an agent");
        assert!(agent.packs(), "compress = true packs the agent's pictures");

        // Memory shared with it is mapped as the daemon starts, and memory
        // that is not there stops it.
        let sharing = |memory: &std::path::Path| -> config::Config {
            toml::from_str(&format!(
                "[enc_agent]\naddress = \"192.0.2.1:5990\"\nshared_memory = {:?}\n",
                memory.display().to_string()
            ))
            .unwrap()
        };
        let memory = dir.join("memory");
        let why = format!("{:#}", enc_agent(&sharing(&memory), &path).unwrap_err());
        assert!(why.contains("shared memory"), "{why}");
        std::fs::File::create(&memory)
            .unwrap()
            .set_len(1 << 20)
            .unwrap();
        enc_agent(&sharing(&memory), &path)
            .unwrap()
            .expect("an agent");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
