# Setting up the encoding agent

Experimental. The encoding agent, `wlshare-enc-agent`, lets a wlshare daemon
delegate its encoding to another machine. The daemon sends the agent what
changed of each picture, [packed](#packed-pictures-over-the-network), or
writes it into memory the two share, and is sent the coded frame back. The
agent codes it with the same encoders the daemon would have used. It is for
a wired link that is very fast, as a virtual machine has to the host it runs
on: a guest with no GPU hands its video to a host that has one, or a guest
short of processors hands it to a host with more to spare.
[`architecture.md`](https://github.com/andrewtheguy/wlshare/blob/main/docs/architecture.md#the-encoding-agent)
says how it works and why; this is how to set it up.

## What it is for

Two machines with a wired link between them that is very fast:

- **A virtual machine and its host**, which is the case it was made for. The
  guest runs wlshare; the host, which has the GPU or the processors the
  guest lacks, runs the agent. The pictures cross a bridge inside the one
  machine, which no network card's speed holds back.
  [A virtual machine and its host](#a-virtual-machine-and-its-host) is that
  setup from start to finish. A container is the same as a guest, and a
  guest or container beside it that has the host's GPU passed in does for
  the host. A QEMU guest can also share memory with the agent and not send
  it the pictures at all, which is what this setup is best with:
  [Shared memory with the guest](#shared-memory-with-the-guest).
- **A Mac and the Linux guest it runs**: the agent on the Mac, coding by
  its hardware encoder through VideoToolbox what a guest with no GPU of its
  own would code on its processors, over the network alone:
  [On a Mac](#on-a-mac).
- **Two wired machines on a LAN**: gigabit or faster, the pictures
  [packed](#packed-pictures-over-the-network) on their way.

How fast depends on what moves. Only what changed of a picture is sent, so a
still desktop sends nothing and a typed letter a few kilobytes; a video
filling the screen is the whole picture every frame. In H.264 at 4:2:0,
the base video, at 1920×1080 that is 3 MB a frame, about 750 Mbit/s at 30
frames a second, and at 3840×2160 four times that, 3 Gbit/s; packed, about
half of it at 1920×1080 and under two fifths at 3840×2160 where it packs as
the video measured did. At 4:4:4 it is more: three times that until packed,
9 Gbit/s at 3840×2160
([the figures at 4:4:4](#packed-pictures-over-the-network)). A link
that cannot carry it has the frame rate fall, and a frame that takes five
seconds ends the session. At 4:4:4 (zDesk's *Video 4:4:4 (alpha)*) a frame
is three, one for each of the picture's planes, each a picture of H.264,
coded one after another and each given its own five seconds.

It is not for Wi-Fi, a link between sites, or the internet. The pictures
cross the link in the clear, packed or not: the key the two machines share
proves each to the other and encrypts nothing.

Three things to know before choosing it:

- **All or nothing.** With the agent enabled, every picture the daemon
  codes is coded there: H.264, the default video and the tiles' regions;
  and the video at 4:4:4 (zDesk's *Video 4:4:4 (alpha)*), H.264 in three
  planes, three streams where the video at 4:2:0 is one, or one stream of
  HEVC by a Mac's agent ([On a Mac](#on-a-mac)). With it not enabled, the agent is asked
  for nothing, whatever the daemon's machine lacks.
- **The same encoders either way.** The agent has the daemon's encoders and
  chooses between them as the daemon would: H.264 by its hardware encoder,
  through VA-API (VideoToolbox on a Mac), where it has one and the daemon's `video_encoder` is
  `"prefer-hardware"`, its default, and by libx264 on its processor where it
  has none or `video_encoder` is `"prefer-software"`. A picture comes out the same whichever machine codes it.
- **No fallback.** A daemon set to an agent codes nothing itself. With the
  agent away, a session that needs a stream ends, and the next one tries
  the agent again. Falling back to the daemon's own encoders is
  [on the roadmap](https://github.com/andrewtheguy/wlshare/blob/main/docs/roadmap.md#falling-back-from-an-agent-that-is-away).
- **One daemon an agent.** An agent codes for one daemon at a time. Give each
  daemon an agent of its own.

## The agent's machine

Any machine codes with libx264, which the package brings. For
H.264 on a GPU, it needs one with a VA-API H.264 encoder and that GPU's
driver: Intel's (`intel-media-va-driver`, or
`intel-media-va-driver-non-free` for some chips) or Mesa's for AMD
(`mesa-va-drivers`). `vainfo` says what the machine has:

```sh
sudo apt install vainfo
vainfo --display drm --device /dev/dri/renderD128 | grep H264
```

A line with `VAEntrypointEncSlice` or `VAEntrypointEncSliceLP` beside an
H.264 profile is an encoder the agent can use. In a container, the host's
render node (`/dev/dri/renderD128`) has to be passed in, and the account the
agent runs as needs to open it: the `render` group, which the package's unit
joins.

### Install

Each [release](https://github.com/andrewtheguy/wlshare/releases) has the
agent's package beside the daemon's, for Debian trixie and Ubuntu 26.04
(resolute), on amd64 and arm64: `wlshare-enc-agent-<suite>-<arch>.deb`. It
depends on libva and libx264, the encoders' libraries, and a
`systemd-sysusers` (systemd's own, on most machines) that makes the render
group its unit runs in where the machine has none, and brings nothing else
of the daemon's.

```sh
sudo apt install ./wlshare-enc-agent-trixie-amd64.deb
```

Both machines run the same release of wlshare: an agent and a daemon of
different versions of the link refuse each other. Installing the package
starts nothing. Upgrading it restarts an agent that is running, which ends
the streams it was coding and the sessions they were for; removing it stops
the agent, and purging it (`apt purge`) removes the key as well.

### Configure and start

The package's unit reads two values from `/etc/default/wlshare-enc-agent`:

```sh
# An address of this machine, and a port of your choosing.
LISTEN=192.168.1.20:5990
# Where the daemon connects from.
ALLOW=192.168.1.10/32
```

`ALLOW` is required, as IPv4 or IPv6 CIDR blocks with commas between them.
One address is a `/32`, or a `/128` for IPv6. The agent closes a connection
from anywhere else without answering. Name the daemon's own address, not its
network: every address allowed may try the key, though one with the wrong key
gets no answer either.

```sh
sudo systemctl enable --now wlshare-enc-agent
journalctl -u wlshare-enc-agent
```

A working agent logs the encoders it found and where it listens:

```
generated a key into /var/lib/wlshare-enc-agent/enc_agent.key: the daemon's [enc_agent] table needs a copy of the file
hardware H.264: /dev/dri/renderD128 through VA-API, its shader encoder
H.264 by that hardware for a daemon that prefers it and by libx264 at superfast for one that does not
encoding agent on 192.168.1.20:5990, for a daemon at 192.168.1.10/32: experimental, the pictures in the clear
```

On a machine with no hardware encoder, the second and third lines are one:
`no hardware H.264 encoder here`, and H.264 by libx264.

If a firewall runs on the machine, open the port to the daemon's address.

### Without the package

The agent is one binary that links libva and libx264 and nothing else of
wlshare's. On a machine with Rust, `libva-dev`, `libx264-dev` and
`libclang-dev`:

```sh
cargo build --release -p wlshare-enc-agent
target/release/wlshare-enc-agent --listen 192.168.1.20:5990 --allow 192.168.1.10/32
```

Run this way it keeps its key in `$XDG_CONFIG_HOME/wlshare/enc_agent.key`,
or the file `--key-file` names, and needs `libva2`, `libva-drm2`, libx264
and, for the hardware, the driver on the machine it runs on.
`--allow` is repeated, or given commas, for more than one block.

### On a Mac

The agent runs on a Mac with Apple silicon and macOS 15 (Sequoia) or later, for a
daemon in a Linux guest on it (UTM, Parallels, VMware Fusion, or anything
else on Apple's Virtualization framework) or on another machine wired to
it. The desktop's video is coded by the Mac's hardware encoder, through
VideoToolbox, for a daemon whose `video_encoder` prefers the hardware, and
by libx264 for one that prefers software. The tiles' H.264 regions (zDesk's
*Settles to lossless*) are coded by libx264 either way: their size follows
what moves, and VideoToolbox refuses some of the shapes they can be. It takes its pictures over the network alone:
there is no `--shared-memory` on a Mac, and a daemon with `shared_memory`
set is told so and gets no stream.

It codes the video at 4:4:4 as HEVC too, by the same hardware, where
VideoToolbox codes it in the shape the page's hevc-wasm decodes, which the
agent tries as it starts and logs: one stream of the whole picture in
place of three planes of H.264, for a client that takes it (zDesk on
Chrome, Edge or Firefox on a desktop, decoding it natively or through
hevc-wasm; not a browser whose decoder hands HEVC at 4:4:4 back at 4:2:0, as
Safari 27.3.1's does).
A daemon that prefers software asks for none, the Mac's HEVC being its
hardware's alone, nor does one whose desktop has more luma samples than
HEVC's level 6.2 allows: those, and every other client, are sent the
three planes. It is best effort
([As HEVC at 4:4:4, from a Mac's agent](architecture.md#as-hevc-at-444-from-a-macs-agent)).

Each [release](https://github.com/andrewtheguy/wlshare/releases) has
`wlshare-enc-agent-macos-arm64.tar.gz`: the binary and a launchd agent to
run it with; this guide is read here, not shipped in it. It links libx264 from [Homebrew](https://brew.sh),
as the Debian package links Debian's, and nothing else past macOS's own:

```sh
brew install x264
tar xzf wlshare-enc-agent-macos-arm64.tar.gz
cd wlshare-enc-agent-macos-arm64
xattr -d com.apple.quarantine wlshare-enc-agent   # downloaded, so not opened by Gatekeeper
sudo install -m 755 wlshare-enc-agent /usr/local/bin/
```

Run it once by hand, with the guest's bridge as the two addresses: under
UTM's shared network the Mac is `192.168.64.1` and the guest an address
after it, which the guest keeps by a static address or a reservation.

```sh
wlshare-enc-agent --listen 192.168.64.1:5990 --allow 192.168.64.2/32
```

```
generated a key into /Users/me/.config/wlshare/enc_agent.key: the daemon's [enc_agent] table needs a copy of the file
hardware H.264: VideoToolbox
hardware HEVC at 4:4:4: VideoToolbox
HEVC at 4:4:4 by VideoToolbox, in the shape hevc-wasm decodes
H.264 by that hardware for a daemon that prefers it and by libx264 at superfast for one that does not
encoding agent on 192.168.64.1:5990, for a daemon at 192.168.64.2/32: experimental, the pictures in the clear
```

macOS asks the first time whether `wlshare-enc-agent` may accept incoming
connections, where the firewall is on: allow it. Copy the key to the daemon
([The daemon's machine](#the-daemons-machine)): on a Mac it is the file the
first line names, `~/.config/wlshare/enc_agent.key` (or `--key-file`'s),
readable by your account alone. To have it start at login
and keep running, set the same two addresses, and the log's path, in
`dev.zdesk.wlshare-enc-agent.plist`, then:

```sh
cp dev.zdesk.wlshare-enc-agent.plist ~/Library/LaunchAgents/
launchctl bootstrap gui/$(id -u) ~/Library/LaunchAgents/dev.zdesk.wlshare-enc-agent.plist
```

`launchctl bootout gui/$(id -u)/dev.zdesk.wlshare-enc-agent` stops it, and
removing the file from `~/Library/LaunchAgents` keeps it from starting
again. The agent codes nothing while the Mac sleeps, as the guest runs
nothing.

Homebrew upgrades libx264 in its own time, and a libx264 of a new version
is a library of a new name: an agent that no longer starts, saying
`Library not loaded: …/libx264.164.dylib`, wants the release built against
the one Homebrew has now, or a build of its own. Building it on the Mac
needs Rust, Xcode's command line tools and Homebrew's x264, and the source
of the release the guest's wlshare is, its tag `v<version>`:

```sh
git clone --depth 1 --branch v<version> https://github.com/andrewtheguy/wlshare
cd wlshare
./scripts/build-macos-agent.sh   # dist/macos/arm64/wlshare-enc-agent-macos-arm64.tar.gz
tar xzf dist/macos/arm64/wlshare-enc-agent-macos-arm64.tar.gz -C dist/macos/arm64
sudo install -m 755 dist/macos/arm64/wlshare-enc-agent-macos-arm64/wlshare-enc-agent /usr/local/bin/
```

Built on the Mac, it is not quarantined. Restart the agent after, by
`launchctl kickstart -k gui/$(id -u)/dev.zdesk.wlshare-enc-agent` where
launchd runs it.

Homebrew's libx264 may be a later build than Debian's: coded at the same
settings, its stream is not byte for byte the one a Linux agent's would be.

## The daemon's machine

Copy the agent's key to it. The agent generated the key on its first start,
and its log's first line said where: under the package's unit it is
`/var/lib/wlshare-enc-agent/enc_agent.key`, readable by root, and on a Mac
`~/.config/wlshare/enc_agent.key`, your account's. The daemon looks for `enc_agent.key` beside its
configuration file:

```sh
# on the agent's machine
sudo cat /var/lib/wlshare-enc-agent/enc_agent.key   # on a Mac: cat ~/.config/wlshare/enc_agent.key
# on the daemon's, as the account wlshare runs as
install -m 600 /dev/stdin ~/.config/wlshare/enc_agent.key   # paste, then Ctrl-D
```

Then name the agent in the daemon's configuration, `config.toml`:

```toml
[enc_agent]
enabled = true
address = "192.168.1.20:5990"
# key_file = "/home/me/.config/wlshare/enc_agent.key"   # default: beside this file
```

`enabled` is required: `true` codes every picture on the agent, and `false`
keeps the table without using it, its key not read, the daemon coding on its
own. `video_encoder` means the same either way: `"prefer-hardware"`, its
default, codes H.264 by the hardware where the machine that codes has some,
and `"prefer-software"` by libx264. The pictures are packed on their way
unless `compress = false` says otherwise:
[Packed pictures over the network](#packed-pictures-over-the-network).

`address` is the agent's own address and the port it listens on, what its
`LISTEN` says: with `LISTEN=0.0.0.0:5990`, an address of the agent's machine
and port 5990. It is not the address in `ALLOW`, which is this machine's, the
one the daemon connects from. A host name of the agent's works too, and is
taken at the first address it has. Where that name has both an IPv6 and an
IPv4 address, write the agent's address itself, of the family `LISTEN` is:
the daemon then connects from its own address of that family, which is the
one `ALLOW` has to hold.

Restart the daemon (`systemctl --user restart wlshare`). Its log says which
it found:

```
H.264: the agent at 192.168.1.20:5990, experimental, by its hardware where it has some, libx264 where not
```

or, with the agent not answering, a warning that says why, and that sessions
fail until it does. The daemon starts either way.

## Packed pictures over the network

Every picture wlshare sends the agent over the network is packed first,
unless [turned off](#turning-it-off), since between two machines on a LAN
the link is what a picture waits on. It is exact: the agent's
encoder is handed the same picture, sample for sample, and codes the same
stream. The video measured, a street driven down in daylight, is then
about half of the bytes at 1920×1080 and under two fifths at 3840×2160, and a
desktop a tenth to three tenths of what it sent, which was less to begin
with:

| The video measured, filling the screen, 30 frames a second | as it is | packed |
| --- | --- | --- |
| 1920×1080 | 750 Mbit/s | about 360 |
| 3840×2160 | 3 Gbit/s | about 1120 |

How far a picture packs is the picture's. Each sample is predicted from its
neighbours, and what is written is its error, the sample less the
prediction, wrapping within its 8 bits. A block of 32 is written at the
bits its largest error needs: none where all 32 are zero, no more than 2 of
a sample's 8 where they are from −2 to 1, no more than 4 where they are
from −8 to 7, and all 8 where one is 64 or more or under −64, as in noise
over the whole range. A rectangle's first sample has nothing to predict it,
so it is its own error, wrapping as the rest do, a sample of 235 being −21,
and written as any other is: a flat rectangle still has one block at up to
8 bits in each plane.
It is the size of the errors that counts, not whether the picture is noisy:
faint noise still packs well. A row that is the row above it again, sample
for sample, is one byte, which is most of a page's margins and of a
window's flat ground.

Before its blocks each row carries that one byte and half a byte for each
block, rounded up to a whole byte, and its last eight samples are written
whole. So a row that needs all 8 bits is more than it was: 2% more where
it is 1920 or 3840 samples wide, and more where it is narrow or its last
eight are not full, 4% at 48 samples, 8% at 130 and 13% at 16.

Reckon a link by what the pictures pack to and how many there are a second.
A gigabit link carries about 940 Mbit/s of pictures, the rest being
Ethernet's, IP's and TCP's own bytes: at 30 frames a second, 3.9 MB a
frame. In H.264 at 4:2:0, the base video, every 1920×1080 picture is
under that, 3.2 MB packed at its worst,
about 760 Mbit/s. A 3840×2160 picture is 12.4 MB, 3 Gbit/s of them at 30
frames a second, and 31% of its bytes is what the link carries: the
measured video is 38% and 1120 Mbit/s, more than the link carries. The
wire alone has time for 25 of its 30 frames a second, and each frame is
packed before it is sent and coded after it is read, in the same time, so
fewer than that are made, and fewer still of a video with more in it. So
a gigabit link has room for any video at 1920×1080 and not for one that
fills a 3840×2160 screen at 30 frames a second, which wants a faster link. What is past a link is a video whose packed megabits a second are
over what it carries, whatever its share of its bytes and its frames a
second, and that one's frame rate falls as it would with nothing
packed. The agent's log, below, says what a stream's pictures packed
to and in how many frames: the megabytes a frame, times 8 and the frames a
second, are its megabits a second.

A picture at 4:4:4 carries the colour whole: three planes the desktop's
size where 4:2:0 has one and a half. In H.264 it is three pictures at
4:2:0, one a plane, each packed as the video's pictures are, with colour of
its own that is flat and packs to nearly nothing; copied
([`compress = false`](#turning-it-off)), it crosses whole, three times
H.264 at 4:2:0's, 9.3 MB a 1920×1080 picture and 37.3 MB a 3840×2160 one.
Packed, a 1920×1080 video sample playing full screen crossed in 1.6 times
its bytes at 4:2:0, about 2.4 MB a picture, 570 Mbit/s at 30 frames a
second
([measured](https://github.com/andrewtheguy/wlshare/blob/main/docs/video-performance.md#h264-at-444-in-three-planes)).
So a gigabit link has room for such a video at 1920×1080, but less to spare
than at 4:2:0, and a picture of noisier colour packs less. 3840×2160 at
4:4:4 was not measured packed. As an estimate for a full-screen video like
the sample, 1.6 times the 1120 Mbit/s that video packs to at 3840×2160 and
4:2:0 is about 1.8 Gbit/s at 30 frames a second, past the 3.9 MB a picture a gigabit link carries at that
rate, so it would want a faster link; what crosses depends on how much of
the desktop changes, how well it packs and its frame rate, and a desktop
where less moves needs less.

Packing costs wlshare's machine one to two milliseconds of its processor
for a whole 1920×1080 picture of that video at 4:2:0, and the agent's a
little more to unpack it, by the processor: 1.7 ms and 2.2 on an Intel i5-8400T, 1.1 and
1.3 on an AMD EPYC 9845. It is four times that at 3840×2160, and a quarter
of it for a scrolled page
([measured](https://github.com/andrewtheguy/wlshare/blob/main/docs/video-performance.md#the-encoding-agents-link)).

The agent's log says what a stream came to once it ends:

```
its stream ended after 510 frames: 1586.3 MB of pictures in, sent as 419.0 MB, and 32.5 MB of stream out, 6.0 ms a frame in the encoder
```

### Turning it off

Packing is on by default because few links between two machines carry
whole pictures sustained, and not only in bursts, sooner than they pack.
Where you are sure yours does, turn it off, and the pictures are sent as
they are:

```toml
[enc_agent]
enabled = true
address = "192.168.1.20:5990"
compress = false
```

The one measured is a virtual machine's bridge to the host it runs on, the
agent there, with no shared memory: a whole picture crosses it in about a
millisecond, and packing it cost about 3 ms of the host's processor a
1920×1080 frame, net of what sending under half the bytes saves, and 12 ms
a 3840×2160 one, where the frames were 7% fewer, on an Intel i5-8400T,
against 0.0.138 sending the pictures straight from where they lie. Turned
off, which copies each row once before sending it, it costs 0.6 ms more
than 0.0.138 a 1920×1080 frame and 2.8 ms a 3840×2160 one, giving back
about four fifths of packing's cost and three quarters, its frames 0.0.138's
within 1%
([measured](https://github.com/andrewtheguy/wlshare/blob/main/docs/video-performance.md#the-encoding-agents-link)).
Sent as they are, a video filling a 1920×1080 screen is 750 Mbit/s at 30
frames a second and one filling a 3840×2160 screen 3 Gbit/s in H.264 at
4:2:0, and three times that at 4:4:4, every second it plays: a link that cannot keep that up has the frame rate fall, so where
in doubt leave it on. The agent takes either without being told. With
`shared_memory` set the pictures do not cross the connection, only each
frame's rectangles and the coded frame back, and `compress` does
nothing: [Shared memory](#shared-memory-with-the-guest) is what that bridge
wants most.

## A virtual machine and its host

The setup the agent was made for, start to finish: wlshare in a guest, and
the agent on the host, which has the GPU or the processors the guest
lacks. The two reach each other
over the bridge the hypervisor gave the guest, so both addresses are that
bridge's: the host's address on it is the agent's `LISTEN`, and the guest's
is its `ALLOW`. Here the host is `192.168.1.20` on the bridge and the guest
`192.168.1.10`.

1. **Give the guest an address that stays**, by a DHCP reservation or a
   static address, since the agent's `ALLOW` names it.

2. **On the host**, check the hardware encoder, where there is one
   (`vainfo`, as [above](#the-agents-machine)), then install the agent and tell it the two
   addresses:

   ```sh
   sudo apt install ./wlshare-enc-agent-trixie-amd64.deb
   sudoedit /etc/default/wlshare-enc-agent
   ```

   ```sh
   LISTEN=192.168.1.20:5990
   ALLOW=192.168.1.10/32
   ```

   ```sh
   sudo systemctl enable --now wlshare-enc-agent
   sudo cat /var/lib/wlshare-enc-agent/enc_agent.key
   ```

   The last line prints the key the guest needs. Listening on the bridge's
   address, and not on `0.0.0.0`, keeps the port off the host's other
   networks. If the host runs a firewall, open port 5990 on the bridge to
   the guest's address.

3. **In the guest**, as the account wlshare runs as, save the key and name
   the agent in `~/.config/wlshare/config.toml`:

   ```sh
   install -m 600 /dev/stdin ~/.config/wlshare/enc_agent.key   # paste, then Ctrl-D
   ```

   ```toml
   [enc_agent]
   enabled = true
   address = "192.168.1.20:5990"
   ```

   ```sh
   systemctl --user restart wlshare
   journalctl --user -u wlshare | grep 'the agent at'
   # H.264: the agent at 192.168.1.20:5990, experimental, by its hardware where it has some, libx264 where not
   ```

Both run the same release of wlshare, so upgrade the two together.

The pictures are packed on their way, as everywhere. Where you are sure the
bridge carries them sooner, add `compress = false` to the table
([Turning it off](#turning-it-off)); where the guest can share memory with
the host, the pictures are not sent at all
([Shared memory with the guest](#shared-memory-with-the-guest)).

If the bridge comes up after the agent starts, the agent cannot listen on
its address yet and exits. systemd starts it again every five seconds, so
it is listening shortly after the bridge is up, with nothing to do by hand.

A guest that reaches the host through another address than the one in
`ALLOW` is closed unanswered, and the agent's log names the address it saw:
see below.

## Shared memory with the guest

Where the agent is on the host of wlshare's virtual machine, or in a
container on that host, the two can share memory, and the pictures are not
sent at all: wlshare converts what changed of each one straight into
memory the agent maps too, and the network carries the rest, which is
little. It takes a little over a third off the processor time a frame
costs the host, the conversion of each picture included, and a frame comes
back sooner
([measured](https://github.com/andrewtheguy/wlshare/blob/main/docs/video-performance.md#the-encoding-agents-link)).
Everything above still holds: the agent listens, allows the guest's
address, and proves the key, and an agent anywhere else has only the
network.

The memory is QEMU's `ivshmem-plain` device: a PCI device in the guest whose
memory is a file on the host. What it costs:

- **The guest boots without Secure Boot.** Under it, the guest's kernel
  refuses a process the device's memory.
- **The file is the access control.** Whoever can open the file on the
  host, or the device in the guest, reads the desktop's pictures and can
  write into them. The key covers the network alone.

The memory is laid out by the agent, a picture a stream: in H.264 at
4:2:0, about 3.1 MB a 1920×1080 picture and 12.4 MB a 3840×2160 one. A
stream it has no room for
is refused: its pictures are never sent over the network in the memory's
place. The whole desktop's video stream refused ends its session, as with
an agent that is away, and so does a tiles session's H.264 region opened
for motion it found; a region opened for a change that comes all at once
is sent as still tiles instead, and one made smaller keeps the region it
had. A resized
desktop's stream takes the place its old one lets go. So give it room for
the streams that are open at once: 64 MiB holds twenty 1920×1080
pictures in H.264 at 4:2:0 or five 3840×2160 ones, plenty for a session or
two. A session at 4:4:4 has three pictures for its video, one a plane, so
a 3840×2160 desktop's takes 37 MB of it, and two such displays side by side
(zDesk's second display asks for the codec the first has) take 75 MB, more
than 64 MiB holds: give that 128 MiB. A connection that takes the desktop
over from another can find the old session's pictures still there for the
frame it was coding, so in 64 MiB a 3840×2160 desktop at 4:4:4 can
be refused then. A connection made once the old session has let its
pictures go finds room.

1. **On the host, the file.** It has to be readable and writable by the
   agent's account and no other, and to stay the same file while the agent
   runs. With plain QEMU it is the device's backing file:

   ```sh
   -object memory-backend-file,id=wlshare,share=on,mem-path=/dev/shm/wlshare,size=64M
   -device ivshmem-plain,memdev=wlshare
   ```

   **On Proxmox**, `qm set <vmid> --ivshmem size=64,name=wlshare` adds the
   device, backed by `/dev/shm/pve-shm-wlshare`. Proxmox removes that file
   each time the guest stops and QEMU makes it again, root's, as it starts,
   and Proxmox refuses a container a bind mount from `/dev`. So make the
   file somewhere else, at boot, and have a hookscript point Proxmox's name
   at it before each start:

   ```sh
   # /etc/tmpfiles.d/ivshmem.conf: the agent's account owns it. For an
   # unprivileged container that is its uid on the host, 100000 more.
   d /run/ivshmem-wlshare 0750 101000 101000 -
   f /run/ivshmem-wlshare/wlshare 0600 101000 101000 -
   ```

   ```sh
   #!/bin/sh
   # /var/lib/vz/snippets/ivshmem-wlshare.sh
   set -eu
   if [ "$2" = pre-start ]; then
       ln -sfn /run/ivshmem-wlshare/wlshare /dev/shm/pve-shm-wlshare
   fi
   ```

   ```sh
   systemd-tmpfiles --create /etc/tmpfiles.d/ivshmem.conf
   chmod 755 /var/lib/vz/snippets/ivshmem-wlshare.sh
   qm set <vmid> --ivshmem size=64,name=wlshare --hookscript local:snippets/ivshmem-wlshare.sh
   # the agent in a container: the file's directory, bound into it
   pct set <ctid> --mp0 /run/ivshmem-wlshare,mp=/mnt/ivshmem
   ```

   QEMU opens the file through the link and sizes it, and Proxmox's removal
   at a stop takes the link and leaves the file. Stop the guest and start it
   again (a reboot from inside it does not add a device), and restart the
   container for its mount.

2. **In the guest**, turn Secure Boot off in its firmware setup (on
   Proxmox's OVMF: Esc as it boots, then Device Manager, Secure Boot
   Configuration, untick Attempt Secure Boot, F10);
   `cat /sys/kernel/security/lockdown` says `[none]` once it is. Find the
   device, and give its memory to the account wlshare runs as, here `me`,
   with a udev rule:

   ```sh
   lspci -D -d 1af4:1110
   # 0000:00:14.0 RAM memory: Red Hat, Inc. QEMU Inter-VM shared memory device (rev 01)
   echo 'ACTION!="remove", SUBSYSTEM=="pci", ATTR{vendor}=="0x1af4", ATTR{device}=="0x1110", RUN+="/usr/bin/chown me /sys%p/resource2 /sys%p/resource2_wc"' |
       sudo tee /etc/udev/rules.d/70-ivshmem.rules
   sudo udevadm trigger --action=change --subsystem-match=pci --attr-match=vendor=0x1af4
   ```

   Then name the device's memory in the `[enc_agent]` table:

   ```toml
   [enc_agent]
   enabled = true
   address = "192.168.1.20:5990"
   shared_memory = "/sys/bus/pci/devices/0000:00:14.0/resource2_wc"
   ```

3. **On the agent's machine**, name the file in
   `/etc/default/wlshare-enc-agent`, and let the unit's account open it: the
   unit's own account is made up as it starts and cannot own the file, and
   it sees the rest of the system read-only. A drop-in has it run as the
   file's owner, here `me`, with the file's directory writable:

   ```sh
   # /etc/default/wlshare-enc-agent
   SHARED_MEMORY=/mnt/ivshmem/wlshare
   ```

   ```sh
   sudo systemctl edit wlshare-enc-agent
   ```

   ```ini
   [Service]
   User=me
   ReadWritePaths=/mnt/ivshmem
   ```

   Run by hand, the agent takes `--shared-memory /mnt/ivshmem/wlshare`.

Restart the agent and wlshare. The agent's log names the memory, and each
stream where its picture went:

```
the daemon's pictures in 64 MiB of memory shared with it, /mnt/ivshmem/wlshare
10.22.38.224:58102: a 1920x1080 stream, its picture in shared memory at 0
```

and wlshare's, as it starts:

```
the encoding agent's pictures in 64 MiB of memory shared with it, /sys/bus/pci/devices/0000:00:14.0/resource2_wc
```

To change the size later: the file keeps the length QEMU gave it until the
host reboots, which makes it again, empty, for QEMU to size, and both ends
map it at the length they found as they started. So stop the guest and the
agent, give the file the new length, then start the guest with the new size
and start the agent:

```sh
qm shutdown <vmid>                      # and stop the agent: systemctl stop wlshare-enc-agent
truncate -s 128M /run/ivshmem-wlshare/wlshare
qm set <vmid> --ivshmem size=128,name=wlshare
qm start <vmid>                         # then start the agent
```

`truncate` keeps the file's owner and mode. The agent is stopped first
because the file is cut or grown under its mapping; and a file left at
another length than the device's is one wlshare and the agent do not share
all of: the daemon's log says the two are not the same memory.

## When it does not work

What the logs say, the agent's (`journalctl -u wlshare-enc-agent`) and the
daemon's:

| The log says | What it means |
| --- | --- |
| daemon: ``missing field `enabled` `` in the `[enc_agent]` table | The table has to say whether the agent is used: add `enabled = true`, or `false` to keep the table without using it. |
| agent: `no hardware H.264 encoder here` | No VA-API H.264 encoder was found, or the account cannot open the render node, so the agent codes H.264 by libx264. Where the machine has a GPU, check `vainfo` and the driver; `RUST_LOG=debug` in the agent's environment says what was tried. |
| agent, on a Mac: `VideoToolbox opens none that takes a quantizer on every frame` | The Mac has no hardware encoder that takes a quantizer from wlshare, as a virtual machine may have none: H.264 is coded by libx264. The rest of the line says why. |
| daemon: `VideoToolbox's hardware encoder codes no 5120x2880 picture` | The Mac's hardware encoder codes nothing that large (past 4096×2160 on an M2 Max). Set `video_encoder = "prefer-software"` for libx264, which codes it, or share a smaller desktop. |
| agent: `closed unanswered, being from nowhere this agent allows` | The connection came from an address `ALLOW` does not hold. The line starts with the address the agent saw, which is the one to allow. |
| agent: `its key is not this agent's`, or daemon: `its key is not this daemon's` | The two key files differ. Copy the agent's again. |
| agent: `closed unanswered, the agent being the daemon at …'s` | Another daemon has a stream open. An agent is one daemon's at a time. |
| daemon: `connecting: Connection refused`, or a timeout | Nothing listens at `address`: the agent is not running, `LISTEN` is another address or port, or a firewall is in the way. |
| daemon: `not done within 5s` | The agent stopped answering mid-stream, or the link is too slow for the pictures. The session ends. |
| agent or daemon: `the shared memory`, then `Permission denied` | The account cannot open the file, or the device's memory in the guest: see [Shared memory with the guest](#shared-memory-with-the-guest). `Read-only file system` is the agent's unit without `ReadWritePaths`. |
| daemon: `the daemon shares memory with this agent and the agent none with it` | wlshare has `shared_memory` and the agent no `SHARED_MEMORY`; or the agent is a Mac's (`this agent takes its pictures over the network alone`), which shares none: take `shared_memory` out. |
| daemon: `the two are not the same memory`, or `the two ends map other memory` | The guest's device and the agent's file are not the same memory: another file, or a guest started before the file was made. |
| daemon: `Operation not permitted` mapping the device | The guest booted with Secure Boot on. |
| daemon and agent: `no room for a 1920x1080 picture in the 64 MiB of shared memory` | The memory is full of other streams' pictures. A session whose video stream it is ends, and so does one whose tiles' H.264 region for motion it found it is; a region for a change all at once is sent as still tiles instead, and one made smaller keeps the one it had. A larger `size` makes room: see [Shared memory with the guest](#shared-memory-with-the-guest) for changing it. |

The agent's unit does not start again by itself after refusing its command
line, which is what an unset or mistyped `LISTEN` or `ALLOW` is:
`journalctl -u wlshare-enc-agent` has the reason, and `systemctl restart
wlshare-enc-agent` tries again once the file is fixed.
