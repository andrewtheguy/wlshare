//! `wlshare-enc-agent`: code a wlshare daemon's video on this machine, for a
//! daemon on another. Experimental.
//!
//! A daemon set to an agent codes none of its video itself: every stream is
//! the agent's, coded by the encoders the daemon has ([`wlshare_core`]) and
//! chosen as the daemon would choose them. H.264 by the hardware encoder,
//! which the agent looks for once, at startup, as a daemon does, where it
//! has one and the daemon's `video_encoder` prefers it, and by libx264
//! ([`x264`]) where it has none or the daemon prefers software
//! ([`encoders`]): on Linux the hardware is VA-API's, and on a Mac
//! VideoToolbox's. HEVC at 4:4:4, in the shape hevc-wasm decodes, is coded
//! on a Mac by VideoToolbox where the agent found that encoder at startup,
//! and the agent tells each connection whether it codes it, so that a daemon
//! asks for it, for a client that takes the picture at 4:4:4 in it, only
//! where it does; an agent on Linux codes none. Then it listens, for connections from where it was
//! told its daemon is and nowhere else (`--allow`, which has no default),
//! and every one that proves the pre-shared key is one stream ([`serve`]),
//! for one daemon at a time, whose hardware streams on Linux share a VA
//! display. The key is a file, generated on a first start, which the
//! daemon's `[enc_agent]` table needs a copy of.
//!
//! It is for two machines with a fast link of their own between them: a
//! virtual machine or container and the host it runs on, or a sibling of it
//! there, that has the host's GPU or processors to spare; or a machine wired to a
//! LAN and another on it, the LAN faster than gigabit, or gigabit where the
//! daemon packs its pictures ([`wlshare_core::agent::pack`]), which the
//! agent reads as it reads any without being told.
//!
//! Where it is on a Linux host of the daemon's virtual machine, or in a
//! container there, the two can share memory (`--shared-memory`, the file
//! the guest's `ivshmem-plain` device is backed by): the daemon writes its
//! pictures there and the agent's encoder reads them from where they lie
//! ([`wlshare_core::agent::shared`]). On a Mac the agent takes its pictures
//! over the network alone, a Linux guest's among them.

use std::net::{SocketAddr, TcpListener};
use std::path::{Path, PathBuf};

use anyhow::Context as _;
use clap::Parser;
use log::info;
use wlshare_core::agent::{allow::Net, encoders, link, serve};
use wlshare_core::h264::x264;

#[derive(Parser, Debug)]
#[command(
    name = "wlshare-enc-agent",
    version,
    about = "Codes a wlshare daemon's video on this machine, for a daemon on another (experimental)",
    long_about = "Codes a wlshare daemon's video on this machine, for a daemon on another: every stream the daemon would have coded, by the encoders it would have coded it by. H.264 by this machine's hardware encoder, through VA-API on Linux and VideoToolbox on a Mac, where it has one and the daemon prefers the hardware, and by libx264 otherwise. The daemon names this one in its [enc_agent] table and holds a copy of the key file. For two machines with a fast link of their own: a virtual machine or container and its host, or a sibling there, or two wired machines on a LAN, gigabit or faster, the daemon packing its pictures on their way. --allow says where the daemon is, and a connection from anywhere else is closed unanswered, as is one with another key: name the daemon's own address, since an agent that allows a whole network lets every machine on it try the key. One daemon at a time: while one has a stream open, nobody is let in from any other address. Experimental: the pictures cross the network in the clear, so this is for a trusted LAN, or inside a tunnel."
)]
struct Args {
    /// The address and port to listen on for daemons.
    #[arg(long, value_name = "ADDRESS:PORT", value_parser = listen)]
    listen: SocketAddr,
    /// Where the daemon connects from, as an IPv4 or IPv6 CIDR block: one
    /// address is a /32 or a /128. At least one, and more by repeating the
    /// option or with commas between them.
    #[arg(long, value_name = "CIDR", required = true, value_delimiter = ',')]
    allow: Vec<Net>,
    /// The pre-shared key, generated on first start when the file is missing
    /// (default: $XDG_CONFIG_HOME/wlshare/enc_agent.key).
    #[arg(long, value_name = "FILE")]
    key_file: Option<PathBuf>,
    /// Memory shared with the daemon's machine, which its pictures are
    /// written into rather than sent: the file the daemon's virtual machine's
    /// ivshmem-plain device is backed by, read and written by this account
    /// alone. The daemon's `[enc_agent]` table names its own end, the device.
    /// Linux only: a Mac's agent takes its pictures over the network.
    #[cfg(target_os = "linux")]
    #[arg(long, value_name = "FILE", env = "SHARED_MEMORY")]
    shared_memory: Option<PathBuf>,
}

fn main() -> anyhow::Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let version = format!("{} (link {})", env!("CARGO_PKG_VERSION"), link::VERSION);
    let args = <Args as clap::FromArgMatches>::from_arg_matches(
        &<Args as clap::CommandFactory>::command()
            .version(&*version.leak())
            .get_matches(),
    )
    .unwrap_or_else(|e| e.exit());
    let key = key(&args.key_file.unwrap_or_else(default_key_file))?;

    // The hardware where there is some, for a daemon that prefers it; and
    // with none, libx264 for every H.264 stream, as a daemon on a machine
    // with none has.
    #[cfg(target_os = "linux")]
    let hardware = encoders::Hardware {
        h264: wlshare_core::h264::vaapi::find(wlshare_core::h264::vaapi::moves_its_quantizer),
    };
    #[cfg(target_os = "macos")]
    let hardware = {
        use wlshare_core::videotoolbox::{Codec, find};
        encoders::Hardware {
            h264: find(Codec::H264),
            hevc: find(Codec::Hevc),
        }
    };
    #[cfg(target_os = "macos")]
    if hardware.hevc.is_some() {
        info!("HEVC at 4:4:4 by VideoToolbox, in the shape hevc-wasm decodes");
    } else {
        info!("no HEVC at 4:4:4 here: the picture at 4:4:4 is H.264 in three planes");
    }
    if hardware.h264.is_some() {
        info!(
            "H.264 by that hardware for a daemon that prefers it and by libx264 at {} for one that does not",
            x264::PRESET
        );
    } else {
        info!(
            "no hardware H.264 encoder here: H.264 by libx264 at {}",
            x264::PRESET
        );
    }
    #[cfg(target_os = "linux")]
    let places = match &args.shared_memory {
        Some(path) => {
            use wlshare_core::agent::shared;
            let region = shared::Region::open(path).context("the shared memory")?;
            info!(
                "the daemon's pictures in {} of memory shared with it, {}",
                region.size(),
                path.display()
            );
            Some(shared::Places::new(region))
        }
        None => None,
    };
    // A Mac shares no memory with a daemon: its pictures cross the network.
    #[cfg(target_os = "macos")]
    let places = None;
    let listener =
        TcpListener::bind(args.listen).with_context(|| format!("listening on {}", args.listen))?;
    info!(
        "encoding agent on {}, for a daemon at {}: experimental, the pictures in the clear",
        args.listen,
        args.allow
            .iter()
            .map(Net::to_string)
            .collect::<Vec<_>>()
            .join(", ")
    );
    let codes = hardware.codes();
    serve::serve(
        listener,
        key.into(),
        args.allow,
        places,
        encoders::encoders(hardware),
        codes,
    );
    Ok(())
}

/// Where the agent listens: an address and a port a daemon can be told, so
/// not port 0, which is whichever port is free.
fn listen(written: &str) -> Result<SocketAddr, String> {
    let address: SocketAddr = written
        .parse()
        .map_err(|_| "it is no address:port, an IPv6 address in brackets".to_owned())?;
    if address.port() == 0 {
        return Err("port 0 is no port a daemon can be told: name the one to listen on".to_owned());
    }
    Ok(address)
}

/// The key file where none is named: beside where the daemon's configuration
/// is, were this machine to have one.
fn default_key_file() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("wlshare").join("enc_agent.key")
}

/// The pre-shared key: the file's, or on a first start one generated and
/// written there, readable by this account alone, for the operator to copy
/// to the daemon.
fn key(path: &Path) -> anyhow::Result<Vec<u8>> {
    if !path.exists() {
        use std::io::Write as _;
        let key: String = link::nonce()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        }
        new_file(path, |file| writeln!(file, "{key}"))
            .with_context(|| format!("writing {}", path.display()))?;
        info!(
            "generated a key into {}: the daemon's [enc_agent] table needs a copy of the file",
            path.display()
        );
    }
    link::read_key(path)
}

/// A file made at `path`, this account's alone to read, and filled by
/// `fill`. A file already there is an error and is left as it is; and one
/// that cannot be filled is removed again, being this call's own, so that no
/// later start reads half a key out of it.
fn new_file(
    path: &Path,
    fill: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>,
) -> std::io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt as _;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    fill(&mut file).inspect_err(|_| {
        let _ = std::fs::remove_file(path);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A key file that could not be written whole is not left for the next
    /// start to read; one written is this account's alone; and one already
    /// there is neither written over nor removed.
    #[test]
    fn a_key_file_is_written_whole_or_not_at_all() {
        use std::io::Write as _;
        use std::os::unix::fs::PermissionsExt as _;
        let dir = std::env::temp_dir().join(format!("wlshare-enc-agent-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("enc_agent.key");

        let failed = new_file(&path, |file| {
            file.write_all(b"half a k")?;
            Err(std::io::ErrorKind::StorageFull.into())
        });
        assert_eq!(failed.unwrap_err().kind(), std::io::ErrorKind::StorageFull);
        assert!(!path.exists(), "half a key is no key file");

        new_file(&path, |file| writeln!(file, "{}", "5a".repeat(32))).unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        let first = key(&path).unwrap();
        assert_eq!(first, "5a".repeat(32).into_bytes());

        let again = new_file(&path, |_| Err(std::io::ErrorKind::StorageFull.into()));
        assert_eq!(again.unwrap_err().kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(key(&path).unwrap(), first, "the key there is kept");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// An agent listens where a daemon can be told it does: at an address
    /// and a port, and not at port 0.
    #[test]
    fn an_agent_listens_at_a_port_it_names() {
        for good in ["192.168.1.20:5990", "0.0.0.0:1", "[::]:5990"] {
            assert_eq!(listen(good), Ok(good.parse().unwrap()));
        }
        for bad in [
            "192.168.1.20:0",
            "[::]:0",
            "192.168.1.20",
            "gpu.lan:5990",
            "",
        ] {
            assert!(listen(bad).is_err(), "{bad:?}");
        }
    }
}
