//! The configuration file: what the server listens on, who may connect, which
//! output it shares, where it says whether the desktop is held, and how the
//! virtual keyboard is laid out. A client may always hear the desktop, resize a
//! headless output and set its scale, and lend the desktop its camera and
//! microphone: nothing here turns those off, and the package brings the
//! PipeWire they need.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use anyhow::Context as _;
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// Where to accept clients. With neither `[pam]` nor `[password]` the
    /// session is unauthenticated and not encrypted, so this is a loopback or a
    /// VPN address unless something in front of it encrypts.
    #[serde(default = "default_listen")]
    pub listen: SocketAddr,
    /// RSA-AES with the system login: the client names the account wlshare
    /// runs as and gives its password, PAM checks the two, and the session is
    /// encrypted.
    pub pam: Option<Pam>,
    /// RSA-AES with one configured password and no account at all, for a host
    /// with no system password to spend on a client. Not with `[pam]`: the
    /// server asks for one credential or the other, not both. With neither,
    /// anyone who reaches the port is in.
    pub password: Option<Password>,
    /// The output to capture, by its `wl_output` name; absent means the first
    /// one the compositor lists. While the compositor has no output of this
    /// name another one is shared, and the desktop moves to this one when it
    /// appears.
    pub output: Option<String>,
    /// How many seconds a client taking the desktop is kept from its
    /// ServerInit while the compositor has no `output`, so whatever follows
    /// the state socket has the time to enable it and the client starts on it
    /// rather than on the output shared meanwhile. Zero, the default, keeps
    /// nobody waiting.
    #[serde(default)]
    pub output_wait_secs: u64,
    /// The most frames captured per second; 30 by default, the most the
    /// zDesk page draws, so a frame past it is coded and sent for nothing.
    #[serde(default = "default_max_fps")]
    pub max_fps: u32,
    /// How many seconds a connection has to finish the handshake — the
    /// security exchange and the login — before it is dropped. A client that
    /// asks its user to confirm the server key and then type a password spends
    /// most of this waiting on the person.
    #[serde(default = "default_handshake_timeout_secs")]
    pub handshake_timeout_secs: u64,
    /// Which encoder codes the video stream and the tiles picture's moving
    /// regions, named as a browser's `hardwareAcceleration` is:
    /// [`VideoEncoder::PreferHardware`] by default.
    #[serde(default)]
    pub video_encoder: VideoEncoder,
    /// Whether a tiles picture that holds its dial marks every region it
    /// streams as video for the client to outline
    /// ([`crate::rfb::tiles::TilesEncoder::set_debug`]): for seeing what the
    /// rules make a video of. Off by default.
    #[serde(default)]
    pub motion_debug: bool,
    /// Experimental: another machine's hardware H.264 encoder, through the
    /// agent it runs (`wlshare-enc-agent`), in place of this host's. Used
    /// where the table says `enabled = true` ([`Config::agent`]); then it is
    /// the one H.264 encoder, and a session that needs it while the agent
    /// is away fails. VP9 at 4:4:4 is this host's libvpx with it or without,
    /// and H.264 at 4:4:4 in three planes this host's libx264 with it.
    pub enc_agent: Option<EncAgent>,
    /// The desktop name in ServerInit.
    #[serde(default = "default_name")]
    pub name: String,
    #[serde(default)]
    pub xkb: Xkb,
    /// A Unix socket that tells whoever connects whether a client is on the
    /// desktop, and again whenever that changes; under `$XDG_RUNTIME_DIR`
    /// when the path is relative. `wlshare watch` follows it and runs a
    /// command for each, so the compositor can be told to move the windows
    /// onto a headless output and the monitors back on. Absent means no
    /// socket.
    pub state_socket: Option<PathBuf>,
}

/// The keymap the virtual keyboard uploads and the server resolves keysyms
/// through — RMLVO names, as `xkbcommon` takes them. Empty means the library's
/// default; `XKB_CONFIG_EXTRA_PATH` in the environment adds a search directory
/// for a custom layout.
#[derive(Debug, Default, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Xkb {
    #[serde(default)]
    pub rules: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub layout: String,
    #[serde(default)]
    pub variant: String,
    #[serde(default)]
    pub options: String,
}

/// The `[pam]` table: RSA-AES security with the credentials checked by PAM.
#[derive(Debug, Default, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Pam {
    /// The PAM service name, which is the stack under `/etc/pam.d`.
    #[serde(default = "default_pam_service")]
    pub service: String,
    /// The server's RSA key as PKCS#8 PEM, generated on first start when the
    /// file is missing. Absent means `rsa_key.pem` beside the configuration
    /// file.
    pub rsa_key_file: Option<PathBuf>,
}

/// The `[password]` table: RSA-AES security with one password of the
/// operator's, which no system account has to know about.
#[derive(Debug, Default, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Password {
    /// The password's Argon2 hash as the PHC string `wlshare hash-password`
    /// prints. The password itself is never in this file.
    pub hash: String,
    /// The server's RSA key, as under `[pam]`.
    pub rsa_key_file: Option<PathBuf>,
}

/// Which encoder codes the video, as the `video_encoder` key names it.
#[derive(Debug, Default, Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum VideoEncoder {
    /// A hardware encoder: the encoding agent's where `[enc_agent]` is
    /// enabled, with no fallback; else this host's through VA-API where the
    /// daemon finds one at startup, and libx264 where it finds none.
    #[default]
    PreferHardware,
    /// libx264 and libvpx on this host, the hardware not looked for. Not
    /// with an enabled agent, which codes on its GPU.
    PreferSoftware,
}

/// The `[enc_agent]` table: whether the agent is used, where it listens,
/// and the key it shares.
#[derive(Debug, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct EncAgent {
    /// Whether the agent codes the video, said in so many words: a table
    /// with `enabled = false` is kept and not used, its key not read.
    pub enabled: bool,
    /// The agent's host and port.
    pub address: String,
    /// The pre-shared key, a copy of the agent's file. Absent means
    /// `enc_agent.key` beside the configuration file.
    pub key_file: Option<PathBuf>,
    /// Memory this machine shares with the agent's, which the pictures are
    /// written into rather than sent: in a virtual machine, its
    /// `ivshmem-plain` device's BAR as sysfs gives it to map. Absent means
    /// the pictures cross the connection.
    pub shared_memory: Option<PathBuf>,
    /// Whether the pictures that cross the connection are packed first
    /// (`wlshare_core::agent::pack`), exactly: the video measured in half
    /// of its bytes at 1920×1080, for one to two milliseconds of this
    /// end's processor a picture and a little more of the agent's. On
    /// unless set off; off copies them as they are, for a link that is
    /// sure to carry them, sustained, sooner than they pack. Nothing with
    /// `shared_memory`, whose pictures do not cross.
    #[serde(default = "default_true")]
    pub compress: bool,
}

/// The key file's name where none is given, beside the configuration file.
const ENC_AGENT_KEY: &str = "enc_agent.key";

fn default_pam_service() -> String {
    "wlshare".to_owned()
}

fn default_listen() -> SocketAddr {
    "127.0.0.1:5900".parse().unwrap()
}

fn default_true() -> bool {
    true
}

fn default_max_fps() -> u32 {
    30
}

fn default_handshake_timeout_secs() -> u64 {
    120
}

fn default_name() -> String {
    "wlshare".to_owned()
}

impl Config {
    pub fn load(path: &Path) -> anyhow::Result<Self> {
        let text =
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        let config: Self =
            toml::from_str(&text).with_context(|| format!("parsing {}", path.display()))?;
        config
            .validate()
            .with_context(|| format!("in {}", path.display()))?;
        Ok(config)
    }

    /// What the types cannot say: a rate that is a rate, a timeout a handshake
    /// can finish inside, one answer to the question of who may connect, and
    /// an agent somewhere a connection can be made to, and no agent asked
    /// to code what is to be software.
    fn validate(&self) -> anyhow::Result<()> {
        anyhow::ensure!(self.max_fps > 0, "max_fps must be at least 1");
        anyhow::ensure!(
            self.handshake_timeout_secs > 0,
            "handshake_timeout_secs must be at least 1"
        );
        anyhow::ensure!(
            self.output_wait_secs == 0 || self.output.is_some(),
            "output_wait_secs waits for `output`, which is not set"
        );
        anyhow::ensure!(
            !(self.pam.is_some() && self.password.is_some()),
            "[pam] and [password] are two answers to the same question; keep one"
        );
        if let Some(agent) = &self.enc_agent {
            wlshare_core::agent::client::Agent::check(&agent.address)
                .context("the [enc_agent] table's address")?;
        }
        anyhow::ensure!(
            self.agent().is_none() || self.video_encoder == VideoEncoder::PreferHardware,
            "video_encoder = \"prefer-software\" with the [enc_agent] table enabled: the agent codes on its GPU; set video_encoder to \"prefer-hardware\" or the agent's enabled to false"
        );
        Ok(())
    }

    /// The `[enc_agent]` table, where it is there and enabled.
    pub fn agent(&self) -> Option<&EncAgent> {
        self.enc_agent.as_ref().filter(|agent| agent.enabled)
    }

    /// Where the RSA-AES key lives when either table is set: that table's path,
    /// or `rsa_key.pem` beside the configuration file at `config_path`. `None`
    /// when neither is, which is the unauthenticated server.
    pub fn rsa_key_file(&self, config_path: &Path) -> Option<PathBuf> {
        let configured = match (&self.pam, &self.password) {
            (Some(pam), _) => &pam.rsa_key_file,
            (None, Some(password)) => &password.rsa_key_file,
            (None, None) => return None,
        };
        Some(
            configured
                .clone()
                .unwrap_or_else(|| config_path.with_file_name("rsa_key.pem")),
        )
    }
}

impl EncAgent {
    /// Where the pre-shared key lives: the table's path, or
    /// [`ENC_AGENT_KEY`] beside the configuration file at `config_path`.
    pub fn key_file(&self, config_path: &Path) -> PathBuf {
        self.key_file
            .clone()
            .unwrap_or_else(|| config_path.with_file_name(ENC_AGENT_KEY))
    }
}

/// The default configuration path: `$XDG_CONFIG_HOME/wlshare/config.toml`.
pub fn default_path() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("wlshare").join("config.toml")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sample at the repository's root is a configuration this daemon
    /// reads, so a key removed here cannot linger in it.
    #[test]
    fn the_sample_is_a_configuration() {
        let c: Config = toml::from_str(include_str!("../wlshare.example.toml")).unwrap();
        c.validate().unwrap();
    }

    #[test]
    fn defaults_fill_an_empty_file() {
        let c: Config = toml::from_str("").unwrap();
        assert_eq!(c.listen, default_listen());
        assert_eq!(c.max_fps, 30);
        assert_eq!(c.handshake_timeout_secs, 120);
        assert_eq!(c.name, "wlshare");
        assert!(c.xkb.layout.is_empty());
        assert!(c.state_socket.is_none());
        assert!(c.output.is_none());
        assert_eq!(c.output_wait_secs, 0);
    }

    #[test]
    fn the_output_wait_needs_an_output_to_wait_for() {
        let c: Config = toml::from_str("output = \"HEADLESS-1\"\noutput_wait_secs = 10").unwrap();
        c.validate().unwrap();
        assert_eq!(c.output_wait_secs, 10);
        let nothing_named: Config = toml::from_str("output_wait_secs = 10").unwrap();
        assert!(nothing_named.validate().is_err());
    }

    /// The hooks are gone: the daemon says where the desktop stands on its
    /// state socket and runs nothing, and `wlshare watch` is what runs the
    /// commands. A file that still has the table is refused as any unknown key
    /// is.
    #[test]
    fn the_state_socket_is_a_path_and_the_hooks_table_is_no_longer_one() {
        let c: Config = toml::from_str("state_socket = \"wlshare/state.sock\"").unwrap();
        c.validate().unwrap();
        assert_eq!(c.state_socket, Some(PathBuf::from("wlshare/state.sock")));
        assert!(toml::from_str::<Config>("[hooks]\ntaken = \"true\"").is_err());
    }

    #[test]
    fn a_password_table_takes_the_key_and_rules_out_pam() {
        let c: Config = toml::from_str("[password]\nhash = \"$argon2id$v=19$x\"").unwrap();
        c.validate().unwrap();
        assert_eq!(c.password.as_ref().unwrap().hash, "$argon2id$v=19$x");
        assert_eq!(
            c.rsa_key_file(Path::new("/etc/x/config.toml")),
            Some(PathBuf::from("/etc/x/rsa_key.pem"))
        );
        let c: Config =
            toml::from_str("[password]\nhash = \"h\"\nrsa_key_file = \"/k.pem\"").unwrap();
        assert_eq!(
            c.rsa_key_file(Path::new("/etc/x/config.toml")),
            Some(PathBuf::from("/k.pem"))
        );
        // A hash is the whole point of the table, and both tables at once is a
        // question with two answers.
        assert!(toml::from_str::<Config>("[password]\n").is_err());
        let both: Config = toml::from_str("[pam]\n[password]\nhash = \"h\"").unwrap();
        assert!(both.validate().is_err());
    }

    #[test]
    fn pam_defaults_its_service_and_key_beside_the_config() {
        let c: Config = toml::from_str("[pam]\n").unwrap();
        let pam = c.pam.as_ref().unwrap();
        assert_eq!(pam.service, "wlshare");
        assert_eq!(
            c.rsa_key_file(Path::new("/etc/x/config.toml")),
            Some(PathBuf::from("/etc/x/rsa_key.pem"))
        );
        let c: Config =
            toml::from_str("[pam]\nservice = \"vnc\"\nrsa_key_file = \"/k.pem\"").unwrap();
        assert_eq!(c.pam.as_ref().unwrap().service, "vnc");
        assert_eq!(
            c.rsa_key_file(Path::new("/etc/x/config.toml")),
            Some(PathBuf::from("/k.pem"))
        );
        let c: Config = toml::from_str("").unwrap();
        assert_eq!(c.rsa_key_file(Path::new("/etc/x/config.toml")), None);
    }

    #[test]
    fn an_enc_agent_is_an_address_and_a_key_beside_the_config() {
        let c: Config = toml::from_str("").unwrap();
        assert!(c.enc_agent.is_none());
        let c: Config =
            toml::from_str("[enc_agent]\nenabled = true\naddress = \"gpu.lan:5990\"").unwrap();
        c.validate().unwrap();
        let agent = c.agent().unwrap();
        assert_eq!(agent.address, "gpu.lan:5990");
        assert!(agent.compress, "pictures are packed unless it is said");
        let copying: Config = toml::from_str(
            "[enc_agent]\nenabled = true\naddress = \"gpu.lan:5990\"\ncompress = false",
        )
        .unwrap();
        assert!(!copying.enc_agent.unwrap().compress);
        assert_eq!(
            agent.key_file(Path::new("/etc/x/config.toml")),
            PathBuf::from("/etc/x/enc_agent.key")
        );
        let c: Config = toml::from_str(
            "[enc_agent]\nenabled = true\naddress = \"[::1]:5990\"\nkey_file = \"/k\"",
        )
        .unwrap();
        assert_eq!(
            c.enc_agent
                .unwrap()
                .key_file(Path::new("/etc/x/config.toml")),
            PathBuf::from("/k")
        );
        // An agent is somewhere, at a port: an address with none is the
        // configuration's mistake, said when it is read and not found out
        // as an agent that never answers.
        assert!(toml::from_str::<Config>("[enc_agent]\nenabled = true\n").is_err());
        let portless: Config =
            toml::from_str("[enc_agent]\nenabled = false\naddress = \"gpu.lan\"").unwrap();
        let why = format!("{:#}", portless.validate().unwrap_err());
        assert!(why.contains("[enc_agent]") && why.contains("port"), "{why}");
    }

    /// The agent is used where its table says so, and only then: a table
    /// that does not say is refused, and one set off is kept and not used.
    #[test]
    fn an_enc_agent_is_enabled_in_so_many_words() {
        let unsaid: Result<Config, _> = toml::from_str("[enc_agent]\naddress = \"gpu.lan:5990\"");
        let why = unsaid.unwrap_err().to_string();
        assert!(why.contains("enabled"), "{why}");
        let off: Config =
            toml::from_str("[enc_agent]\nenabled = false\naddress = \"gpu.lan:5990\"").unwrap();
        off.validate().unwrap();
        assert!(off.enc_agent.is_some() && off.agent().is_none());
        assert!(toml::from_str::<Config>("").unwrap().agent().is_none());
    }

    /// The hardware is preferred unless the key says software, by the
    /// names a browser's `hardwareAcceleration` has; software with an agent
    /// enabled, which codes on its GPU, is refused, and with one set off is
    /// not.
    #[test]
    fn the_video_encoder_prefers_the_hardware_unless_told() {
        let c: Config = toml::from_str("").unwrap();
        assert_eq!(c.video_encoder, VideoEncoder::PreferHardware);
        let c: Config = toml::from_str("video_encoder = \"prefer-software\"").unwrap();
        c.validate().unwrap();
        assert_eq!(c.video_encoder, VideoEncoder::PreferSoftware);
        assert!(toml::from_str::<Config>("video_encoder = \"hardware\"").is_err());
        assert!(toml::from_str::<Config>("hardware_h264 = true").is_err());
        let with = |enabled: bool, encoder: &str| -> Config {
            toml::from_str(&format!(
                "video_encoder = \"{encoder}\"\n[enc_agent]\nenabled = {enabled}\naddress = \"gpu.lan:5990\""
            ))
            .unwrap()
        };
        let why = format!(
            "{:#}",
            with(true, "prefer-software").validate().unwrap_err()
        );
        assert!(
            why.contains("prefer-software") && why.contains("[enc_agent]"),
            "{why}"
        );
        with(false, "prefer-software").validate().unwrap();
        with(true, "prefer-hardware").validate().unwrap();
    }

    #[test]
    fn the_handshake_timeout_is_configurable_but_never_zero() {
        let c: Config = toml::from_str("handshake_timeout_secs = 30").unwrap();
        c.validate().unwrap();
        assert_eq!(c.handshake_timeout_secs, 30);
        let zero: Config = toml::from_str("handshake_timeout_secs = 0").unwrap();
        assert!(zero.validate().is_err());
    }

    /// The sound, the camera, the microphone and a client's resize are always
    /// on: their keys are refused rather than read and ignored.
    #[test]
    fn the_audio_camera_microphone_and_resize_keys_are_no_longer_keys() {
        for key in [
            "audio = true",
            "camera = true",
            "microphone = false",
            "resize = true",
        ] {
            assert!(toml::from_str::<Config>(key).is_err(), "{key}");
        }
    }

    #[test]
    fn unknown_keys_are_refused() {
        assert!(toml::from_str::<Config>("port = 5900").is_err());
    }
}
