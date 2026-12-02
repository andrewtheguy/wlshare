# Roadmap

Work that is planned but not started. Once something here is done, its design
moves to [`architecture.md`](architecture.md) and it comes off this list; once
it is measured and set aside, it comes off too, its figures kept in the
measurements' documents. What
a section puts *under consideration* is not planned: it is held back by what
it costs, which it says, until that is settled.

## Text's colour on the whole-desktop stream

`WLSV` is H.264 at 4:2:0, by the GPU through libva where there is one and
libx264 where there is none, each frame at the quantizer the walk asks
([The video encoding](architecture.md#the-video-encoding)). What is left is
text's colour, which 4:2:0 halves. VP9 at 4:4:4 keeps it in software, and
H.264 in three planes on the hardware H.264 encoder a machine already has
([below](#h264-at-444-in-three-planes)); HEVC would keep it in one stream.

- **HEVC 4:4:4.** `VAProfileHEVCMain444` on Intel's low-power encoder, from
  Ice Lake: a second set of the headers and parameter buffers the daemon
  hands libva for H.264, not a second design. NVIDIA has no VA-API encoder
  and would be a backend of its own over NVENC, which codes it on a T4 and
  an L4, as a Mac's VideoToolbox does, each decoding the others' at
  1920x1080 and 3840x2160, the sizes tried
  ([HEVC at 4:4:4 in hardware](video-performance.md#hevc-at-444-in-hardware));
  AMD has no 4:4:4 encoder at all. A browser decodes HEVC only where its
  machine's decoder does, and 4:4:4 on fewer, so the gateway keeps a 4:2:0
  stream for the rest. In software it is not an option: libx265 costs nine
  times the progressive tiles' processor
  ([HEVC at 4:4:4 in software](video-performance.md#hevc-at-444-in-software)).
  Behind an encoding agent it takes the stream at 4:4:4 the link already
  has, a mock its encoder (below): the picture's three planes, the codec
  named as the stream opens.

## H.264 at 4:4:4 in three planes

The daemon codes it for a client that lists `WLS4`
([As H.264 at 4:4:4, in three planes](architecture.md#as-h264-at-444-in-three-planes)):
the picture's three planes, each an H.264 stream at 4:2:0 by the encoder the
video has, the GPU's where there is one. What is left before a person can
choose it:

- **zDesk.** The gateway lists `WLS4` for a session that asks for the
  picture, on `wlshare-proto` at the tag that has it, and passes each frame
  on as it came. The page splits a frame (`split_planes`), decodes each
  plane with a WebCodecs decoder of its own, and puts the three together in
  a shader from the decoders' own pictures, each sample a converted pixel's
  luma, by the protocol's text. A picker option beside *VP9 4:4:4 (alpha)*,
  greyed where a browser will not open three H.264 decoders at the
  desktop's size; then its page on zdesk.dev.
- **On the encoding agent.** A daemon set to an agent codes the three
  planes by libx264 on its own processor, which is the opposite of what the
  agent is for. Each plane is a stream at 4:2:0 as the link already
  carries: three streams open where the video has one, each sent the luma
  rows that changed of its plane, its chroma flat and never changing. What is to
  be settled is whether the three are three connections, as three streams
  are today, or one that carries a frame of all three, and the agent's
  hardware coding three sessions at once.
- **Measured.** Bytes, processor and decibels over the samples, beside the
  4:2:0 video, the VP9 at 4:4:4 and the progressive tiles: `motion-bench`
  and `walk-sim` taught the three planes, libx264's on lab1 and the
  hardware's on testdesktop2. Whether the three planes are coded one after
  another, as now, or beside each other on three threads is decided by that:
  a frame with colour in it waits on three encodes.
- **The quantizer a plane.** All three are asked at the dial's QP. Whether
  `U` and `V` asked coarser than `Y` are seen to be, an eye taking less of
  colour's detail than of luma's, is measured with the rest.

## A hardware encoder at 4:4:4 on the encoding agent

The agent codes by its machine's hardware alone
([The encoding agent](architecture.md#the-encoding-agent)), and its link
has a second codec beside H.264 for a picture at 4:4:4, the picture's
three planes across the link: HEVC's Main 4:4:4 at eight bits. No encoder
of it is written. A mock stands in its place (`wlshare-core`'s `hevc.rs`),
its frames records of what it was handed and no stream, and no session
opens a stream in it, the wire having no codec for HEVC. A client's VP9 at
4:4:4 is libvpx on the daemon's own processor, with the agent enabled too,
as its H.264 at 4:4:4 in three planes is libx264 there
([above](#h264-at-444-in-three-planes)),
and `video_encoder = "prefer-software"` with the agent enabled is refused,
the agent being for its GPU.

- **A hardware encoder at 4:4:4 in the mock's place**, HEVC's (above), on
  the same link: it opens where the mock does and takes the picture the
  mock takes, through VA-API where the agent's GPU has
  `VAProfileHEVCMain444`, and over NVENC where it is NVIDIA's.
- **A codec on the wire for it.** A client asks for the video in HEVC at
  4:4:4 as it asks for VP9 by `WLS9`: a codec in `wlshare-proto`, the
  protocol's version with it, and a coder in the daemon that opens the
  agent's stream, or its own hardware's. The client's choice of codec
  stays a choice of codec, with no key of its own. Until then nothing
  reaches the mock but its tests.
- **What `prefer-software` beside an enabled agent means** is decided
  then, against what the agent codes.

## The encoding agent's rows, uncompressed

With `compress = false` and no shared memory, the daemon copies each row of
what changed into the stream's buffer, a byte before it, and sends it from
there, the same format and the same buffer as packed rows
([The encoding agent](architecture.md#the-encoding-agent)). Over a guest's
bridge to its host that copy costs 0.6 ms of processor a 1920×1080 frame
more than 0.0.138's sending the rows from the picture itself, and 2.8 ms a
3840×2160 one, all of it the daemon's
([measured](video-performance.md#the-encoding-agents-link)).

### Under consideration

#### Rows sent from the picture

The rows handed to the kernel where they lie in the picture, zero-copy, as
0.0.138 sent them: the 0.6 ms and the 2.8 ms back, about 2% of a core at
1920×1080 and 30 frames a second and 8% at 3840×2160, for `compress = false`
without shared memory alone. What holds it back is what comes back with it:

- **A failed frame's picture.** The kernel may still be reading the rows
  when a frame fails by its time or its connection, so the stream's planes
  go to a release thread until the kernel says it is done and the stream
  is given fresh ones, black, where today the buffer is handed over and the
  picture is not touched.
- **The row's byte.** Either a frame's flag says its rows are bare, a
  second format and a second reader at the agent, as 0.0.138 had; or each
  row's byte is a slice of its own before the row, the one format kept.
  That second way trades one copy for another: a whole 1920×1080 frame is
  then 3,242 slices of about 960 bytes each, where it is 3 today (the
  frame's header, the rectangle's and the buffer) and was 4 in 0.0.138
  (each plane whole), and a frame whose slices are under 16 KiB on average
  is not sent zero-copy (`agent/zerocopy.rs`), so the kernel copies the
  rows where the daemon no longer does. What that nets is to be measured;
  zero-copy from the picture, which is what 0.0.138's saving was, means
  the flag, and both formats.

It is taken up if 3840×2160 over a guest's bridge without shared memory
turns out to matter.

## A drag from one display onto the other

On *All Displays* each display is a connection of its own, with a pointer of
its own aimed at its output ([A display beside](architecture.md#a-display-beside)),
so a window dragged in the first display's tab stops at its output's edge. The zDesk
page already lets a drag past the edge through while a second display's tab is
listed, as a position past the tab's own (negative, or beyond its width), and
an RDP host or a Mac, one desktop spanning both displays, takes it onto the
second. For wlshare the gateway clamps it to RFB's unsigned 16 bits, and the
daemon holds whatever is left at the edge.

- **A position past the edge, carried signed.** A private message carries the
  pointer's position signed, so a drag left or up is carried as well as one
  right or down: a new message in `wlshare-proto`, and the protocol's version
  with it. The daemon aims every motion over the whole layout from the outputs'
  boxes ([Input and clipboard](architecture.md#input-and-clipboard)), so a
  position past a desk's output is a place in the layout like any other: on
  the output that holds it, it is aimed there on the same pointer, with the
  press held, and the compositor's move or drag follows the seat's one cursor;
  on no output, it is held at the edge, as now. The gateway sends the message,
  for a wlshare target with a second display's tab, in place of the clamped
  PointerEvent; released in order, the protocol's tag first. What it costs is
  a layout the daemon has otherwise than the compositor does (a `done` not yet
  arrived), held to the one motion past an edge; tried on labwc and Sway with
  two outputs side by side, a drag each way, before it is released.

## The pointer exact at any fractional scale

The pointer is aimed over the layout from the outputs' boxes, each output's
pixels spread over its box as a pointer mapped to the output had them
([Input and clipboard](architecture.md#input-and-clipboard)). zDesk declares a
density of 1x or 2x, which are whole, and lands every motion on its pixel. At
a fractional scale the box is the pixels over the scale truncated, so a motion
lands short of its pixel by up to two: 2593 at 2.75 on 3456 pixels is 2591.
The scale on the wire is no cure by itself: Sway applies what it is set to
rounded to the 1/120 fractional-scale-v1 carries, so a declared 1.7 is
1.69921875 on the wire and 1.7 applied, and a scale from the compositor's own
configuration (a 1.1, a 1.7) reaches the daemon rounded to 1/256.

- **The scale the pixels are laid out at.** A scale the daemon set is the
  compositor's own where it is whole in both 1/256 and 1/120, every eighth,
  remembered on the head the configuration set; any other is taken as the
  middle of what the wire's step and the box's bounds leave, within half the
  scale in pixels at the far edge. The place is then taken up to the next
  1/256 of a unit, since a client is sent it truncated to one and floors it
  (2593 at 2.75 is 942.909… units, whose step below is 2592). With it, the desk that last moved the
  cursor is aimed again when the layout changes under it, so a press without
  a motion lands where its client last pointed. Tried on branch
  `unbound-pointer`, e2e-tested on labwc and Sway with a declared 2.75 and a
  configured 1.1 and 1.7, and held back as more than 1x and 2x need; it is
  taken up when zDesk offers a fractional density.

## Lossless tiles

What is left of the lossless picture, planar where the desktop is still and
the median predictor's residuals where it moves
([On a lossless list, every tile exact](architecture.md#the-tiles-encoding)).
They are for a desktop client on a LAN, never a phone, a tablet or a page zDesk
flags as tight on memory, none of which they accommodate, so a client decoder
that takes more memory or more of the processor than RDP's planar codec is no
cost against them. Where the desktop is still they are already about a ninth of the
held picture's bytes or less; where it moves the planar runs it had were 6
to 12 times them, nearly all of their 17 GB over the samples, and the median
predictor's that replaced them two thirds of that
([measured](tiles-performance.md#lossless-tiles), with what the encoder's time
went to, and [the predictor's](tiles-performance.md#the-median-predictor)). An
item is measured as the lossless picture was before it is
planned: `motion-bench --tiles-only --lossless` over the samples at every size
on lab1, against it.

### Under consideration

#### JPEG-LS by CharLS for the moving runs

Measured in the daemon's encoder without being built into it: a scratch copy
of the tree whose moving runs go to CharLS, through `motion-bench` over the
samples at every size on lab1, every frame exact
([Through motion-bench](tiles-performance.md#through-motion-bench), after
[the other codecs](tiles-performance.md#other-coders-for-the-lossless-tiles-moving-runs)
that came no nearer). The page's decoding is not measured.
Its cost is what holds it back: against the planar moving runs the lossless
picture then had, 0.56 of their bytes where the median predictor, its moving
runs since, took 0.66, for six times the predictor's processor on the host, a
video at 1920x1080 87 ms a frame. The predictor is JPEG-LS's alone, its
entropy coding left to zstd with no context. JPEG-LS is a codec built for
lossless pictures, as FLAC is for sound: that predictor, a reversible colour
transform, and Golomb-Rice coding by context, which is the most there is to
take off where the desktop moves. CharLS is its library, in Debian and Ubuntu
as `libcharls-dev`, linked from the system as libx264 and libva are. The page
needs a decoder of its own (CharLS in WebAssembly) in place of the
predictor's, and the protocol a body kind for it, `PROTOCOL_VERSION` with it.
A run is coded on any thread, as a median one is, so an update's wait is its
largest run's. It is planned only once the host's processor at the frame rate
is settled, a faster coder or fewer of the runs; then the page's decoding in
WebAssembly, measured on testdesktop2's Chrome.
