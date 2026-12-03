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
text's colour, which 4:2:0 halves. The picture at 4:4:4 (`WLS4`, zDesk's
*Video 4:4:4 (alpha)*) keeps it, as H.264 in three planes on the hardware
H.264 encoder a machine already has, or libx264
([As H.264 at 4:4:4, in three planes](architecture.md#as-h264-at-444-in-three-planes)),
an encoding agent's among them; HEVC would keep it in one stream. `WLS4`
names no codec, so that HEVC can be chosen under it.

- **HEVC 4:4:4 on a Mac's encoding agent.** A Mac's hardware encoder,
  through VideoToolbox in the low-latency mode the agent's H.264 encoder
  already opens there, with a quantizer on every frame, codes HEVC at 4:4:4
  in the one shape hevc-wasm decodes, the shape a High Performance Mac's
  Screen Sharing sends: every desktop sample tried decodes in it to
  libavcodec's frames
  ([HEVC at 4:4:4 in hevc-wasm's shape](video-performance.md#hevc-at-444-in-hevc-wasms-shape)).
  So a browser whose own decoder takes no HEVC at 4:4:4 or loses its
  colour (Chrome on Windows; Safari's WebCodecs, a 4:2:0 picture until
  WebKit's fix of 2026-11-20 ships,
  [the browsers](video-performance.md#hevc-at-444-in-software)) decodes it
  all the same where its zDesk gateway serves hevc-wasm.
  The daemon runs on Linux alone, so this is a session's whose daemon is
  set to an agent on a Mac ([The encoding agent](architecture.md#the-encoding-agent)),
  and no other's. The encoder is `wlshare-core`'s VideoToolbox backend,
  beside its H.264 (`h264/videotoolbox/`), built for a Mac alone: on the
  agent's link it takes the place there of the mock that stands for it
  today (`wlshare-core`'s `hevc.rs`), the codec beside H.264's the link
  already has, its picture three whole planes, named as the stream opens.
  The agent says as the link opens whether it codes HEVC, which only a
  Mac's does. Its stream is tested against libavcodec as every encoder's
  is, and its parameter sets and slice headers held to hevc-wasm's shape
  besides, since a stream of another shape decodes in libavcodec and is
  refused in the page.
- **Chosen, with the three planes to fall back on.** A client keeps asking
  for the picture at 4:4:4 by `WLS4`, with no codec of its own to choose;
  beside it, it says whether it decodes HEVC at 4:4:4 in hevc-wasm's shape,
  which zDesk's page does where its gateway serves hevc-wasm or the
  browser's own decoder takes HEVC at 4:4:4 and keeps its colour. The
  daemon codes the picture as HEVC where its agent is a Mac's and the
  client said so, and as H.264 in three planes otherwise, every client that
  decodes H.264 being sent one or the other. The frame says which, so the
  page opens the decoder it needs, and a stream that changes codec starts
  over at a keyframe. What it costs is a pseudo-encoding and the frame's
  word in `wlshare-proto`, the protocol's version with them, and zDesk's
  page decoding both behind the one choice.

### Under consideration

#### HEVC 4:4:4 on Linux and a Mac alike

HEVC at 4:4:4 from whatever hardware encoder codes a session's streams, the
daemon's own on Linux or its agent's, Linux's or a Mac's.
`VAProfileHEVCMain444` on Intel's low-power encoder, from Ice Lake: a
second set of the headers and parameter buffers the daemon hands libva for
H.264, not a second design. NVIDIA has no VA-API encoder and would be a
backend of its own over NVENC, which codes it on a T4 and an L4, as a Mac's
VideoToolbox does, each decoding the others' at 1920x1080 and 3840x2160,
the sizes tried
([HEVC at 4:4:4 in hardware](video-performance.md#hevc-at-444-in-hardware));
AMD has no 4:4:4 encoder at all. In software it is not an option: libx265
costs nine times the progressive tiles' processor
([HEVC at 4:4:4 in software](video-performance.md#hevc-at-444-in-software)).
What holds it back is the decoder: NVENC's streams, as they were made, are
not hevc-wasm's shape, refused for their asymmetric motion partitions, with
transform skip on and no wavefront besides
([HEVC at 4:4:4 in hevc-wasm's shape](video-performance.md#hevc-at-444-in-hevc-wasms-shape)),
and Intel's was not tried. A stream hevc-wasm refuses reaches only a
browser whose own decoder takes HEVC at 4:4:4, a client's second word
beside the Mac's, and two encoders more for it. It is taken up if a Linux
host's hardware is found to code hevc-wasm's shape, or hevc-wasm comes to
take another.

## Falling back from an agent that is away

A daemon set to an agent codes nothing itself: with the agent away, or
failing a frame, a session that needs a stream ends, and the next one asks
the agent again ([The encoding agent](architecture.md#the-encoding-agent)).
Every encoder the agent codes by is the daemon's too, so the daemon could
code a stream itself while its agent is away, as it would with no agent.

- **A stream moved to the daemon's own encoder, and back.** Where a stream
  cannot be opened on the agent, or fails a frame there, the daemon opens
  it on its own encoder of the codec, chosen by `video_encoder` as at
  startup, and asks the agent again later. A stream moved either way is a
  new encoder with no reference behind it, so its next frame is a
  keyframe, as a stream made again at a new size is: owed at the moment
  of the move, on the stream the walk was running, so the client's decoder
  starts again from it; for three planes, of every plane. A frame that
  failed on the agent is coded again on the daemon's own encoder before
  the session's frame is sent, and the walk is not told of it as a frame
  late on the link. What it costs is the daemon's encoders found and tried
  at startup beside the agent, a hardware encoder's display held or opened
  when a stream falls back, and the daemon's own processor coding what the
  agent had spared it. It is a larger change than routing every stream to
  the agent, chiefly for the keyframe a stream owes wherever it moves, and
  is not built yet.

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
They are for a desktop client on a LAN, not meant for a phone, a tablet or a
page zDesk flags as tight on memory, though they may happen to work on one,
so a client decoder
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
