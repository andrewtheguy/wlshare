//! Input injection: a virtual keyboard and a virtual pointer on the compositor's
//! seat.
//!
//! RFB carries X11 keysyms. The compositor takes evdev keycodes under whatever
//! keymap the virtual keyboard uploaded, so the same keymap serves twice: it is
//! uploaded to the compositor, and searched here for a keycode that produces
//! each incoming keysym. That is why a remapped modifier has to be a *layout*
//! that keeps every key's keysym rather than an option that rewrites it — see
//! the configuration.
//!
//! A character keysym names a character, not a key: the client resolved its own
//! Shift, Caps Lock and AltGr before sending `A` or `€`, and the keycode that
//! produces `A` here is the same one that produces `a`. So the state the
//! compositor will see is checked before every press, and Shift and the
//! level-three shift are pressed or let go around the key when the keycode
//! alone would type another level. A keysym that names a key rather than a
//! character -- Tab, Return, an arrow -- is left alone: it goes out on its
//! keycode under whatever the client holds, so Shift+Tab stays Shift+Tab even
//! though the keycode's shifted level is ISO_Left_Tab, not Tab.
//!
//! A character the keymap has no key for -- `ě` on a US keymap, which a client
//! with a Czech layout sends -- is bound to a key the keymap leaves empty, and
//! the compositor is given the keymap with it before the key, as `wtype` does.
//! The spares are the keymap's empty keys an X11 keycode reaches, so Xwayland's
//! clients are given the character too, and the one typed least recently gives
//! its key up when every spare is taken.
//!
//! The keyboard is the seat's, one for both desks, and what each desk's client
//! holds on it is kept apart: a client leaving or being superseded lets go of
//! its own keys and buttons, and of nothing the other holds. A key both hold
//! is down until the last of them lets go of it.
//!
//! Pointer positions arrive in framebuffer pixels and go to the compositor as
//! absolute positions against the whole layout: each desk's virtual pointer is
//! made with no output, which wlroots spreads over the layout's box, and is
//! sent the place of the pixel on the desk's output as a fraction of that box
//! ([`aim`]). Bound to nothing, the pointer has no binding for the compositor
//! to lose: labwc and Sway map every pointer back to the output its device
//! names, none for a virtual one, when they reload their configuration, which
//! stretches a pointer made with an output over the layout and leaves one made
//! without as it was. Each desk has a pointer of its own, so what its client
//! holds is let go apart from the other's.

use std::collections::{HashMap, HashSet};
use std::os::fd::AsFd;
use std::time::Instant;

use anyhow::Context as _;
use log::{debug, trace, warn};
use wayland_client::QueueHandle;
use wayland_client::protocol::wl_output::Transform;
use wayland_client::protocol::wl_pointer;
use wayland_client::protocol::wl_seat::WlSeat;
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::{
    zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1,
    zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1,
};
use wayland_protocols_wlr::virtual_pointer::v1::client::{
    zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1,
    zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1,
};
use xkbcommon::xkb;

use crate::compositor::Compositor;
use crate::config::Xkb;

const BTN_LEFT: u32 = 0x110;
const BTN_RIGHT: u32 = 0x111;
const BTN_MIDDLE: u32 = 0x112;
/// One wheel notch, in the units `wl_pointer.axis` uses.
const WHEEL_STEP: f64 = 15.0;
/// The extent every absolute motion is against: the layout's box, in this
/// many parts an axis, which is finer than a millionth of a layout unit on
/// any layout there is.
const EXTENT: u32 = u32::MAX;
/// How far inside an output's far edges wlroots keeps a point it puts on the
/// output (`wlr_box_closest_point`): a motion is held that far in, so that it
/// is on the output and not on the neighbour that starts at its edge.
const EDGE: f64 = 1.0 / 256.0;
/// XKB keycodes are evdev codes plus eight.
const EVDEV_OFFSET: u32 = 8;
const XK_SHIFT_L: u32 = 0xffe1;
const XK_SHIFT_R: u32 = 0xffe2;
const XK_ISO_LEVEL3_SHIFT: u32 = 0xfe03;
/// The highest keycode a spare may be: an X11 keycode is a byte, and Xwayland
/// gives its clients no other.
const SPARE_MAX: u32 = 255;

/// The modifier keys pressed or let go around a key so its keysym came out,
/// undone with the key.
#[derive(Default)]
struct Fix {
    /// Pressed for the key.
    pressed: Vec<u32>,
    /// Held, and let go for the key.
    released: Vec<u32>,
}

/// Whether `keysym` names a printable character -- one the client has cased --
/// rather than a key. libxkbcommon gives Tab, Return, BackSpace, Escape and
/// Delete control codepoints, so those count as keys here too.
fn is_character(keysym: u32) -> bool {
    xkb::Keysym::new(keysym)
        .key_char()
        .is_some_and(|c| !c.is_control())
}

/// The modifier state the compositor is told after every key: an `xkb_state`
/// fed each keycode's transitions and nothing else.
///
/// xkb counts the presses of a modifier key and holds the modifier until as many
/// releases have arrived, so a press of a key already down -- a held Control
/// auto-repeating in the browser -- would leave the modifier depressed after the
/// one release that follows, and every later key would be typed under it. Only
/// a keycode going down or coming up reaches the state, and only that reaches
/// the compositor: see [`Keys::send_key`].
struct Modifiers {
    state: xkb::State,
    /// The keycodes the compositor has been told are down.
    down: HashSet<u32>,
}

impl Modifiers {
    fn new(keymap: &xkb::Keymap) -> Self {
        Self {
            state: xkb::State::new(keymap),
            down: HashSet::new(),
        }
    }

    /// Whether the keycode went down or came up: a press of one already down,
    /// or a release of one that is not, changes nothing.
    fn key(&mut self, code: u32, down: bool) -> bool {
        let changed = if down {
            self.down.insert(code)
        } else {
            self.down.remove(&code)
        };
        if changed {
            self.state.update_key(
                xkb::Keycode::new(code),
                if down {
                    xkb::KeyDirection::Down
                } else {
                    xkb::KeyDirection::Up
                },
            );
        }
        changed
    }

    /// The same keys down on another keymap: one with a character bound to a
    /// spare, whose keycodes are this one's. The keys are pressed again in the
    /// new state, so that each modifier comes up with its key there, and what
    /// is locked -- Caps Lock, the layout a group toggle chose -- is carried
    /// over as it is.
    ///
    /// A latch is not. One put back by mask is never taken by a key, so a
    /// latched Shift would shift every key after it; and a keymap is made for
    /// the press of the character bound, the key that would have taken the
    /// latch, whose case the client resolved itself.
    fn on(&self, keymap: &xkb::Keymap) -> Self {
        let mut next = Self::new(keymap);
        for &code in &self.down {
            next.key(code, true);
        }
        let (old, new) = (&self.state, &next.state);
        let mask = (
            new.serialize_mods(xkb::STATE_MODS_DEPRESSED),
            new.serialize_mods(xkb::STATE_MODS_LATCHED),
            old.serialize_mods(xkb::STATE_MODS_LOCKED),
            new.serialize_layout(xkb::STATE_LAYOUT_DEPRESSED),
            new.serialize_layout(xkb::STATE_LAYOUT_LATCHED),
            old.serialize_layout(xkb::STATE_LAYOUT_LOCKED),
        );
        next.state
            .update_mask(mask.0, mask.1, mask.2, mask.3, mask.4, mask.5);
        next
    }
}

/// Give the virtual keyboard a keymap, as the protocol takes it: text, ended by
/// a NUL, in a file.
fn upload(keyboard: &ZwpVirtualKeyboardV1, text: &str) -> anyhow::Result<()> {
    let fd = rustix::fs::memfd_create("wlshare-keymap", rustix::fs::MemfdFlags::CLOEXEC)
        .context("memfd for the keymap")?;
    let mut file = std::fs::File::from(fd);
    std::io::Write::write_all(&mut file, text.as_bytes()).context("writing the keymap")?;
    std::io::Write::write_all(&mut file, b"\0").context("writing the keymap")?;
    keyboard.keymap(1, file.as_fd(), (text.len() + 1) as u32);
    Ok(())
}

/// Keysym → the keycode (and level) that produces it: a keycode an X11 client
/// can be sent first, since Xwayland gives its clients none past [`SPARE_MAX`] --
/// a Czech keymap types € at AltGr+E and on a key of its own past it -- then the
/// lowest level, then the lowest keycode.
fn resolve(keymap: &xkb::Keymap) -> HashMap<u32, (u32, u32)> {
    let rank = |(code, level): (u32, u32)| (code > SPARE_MAX, level, code);
    let mut keycodes: HashMap<u32, (u32, u32)> = HashMap::new();
    for code in keymap.min_keycode().raw()..=keymap.max_keycode().raw() {
        let key = xkb::Keycode::new(code);
        for layout in 0..keymap.num_layouts_for_key(key) {
            for level in 0..keymap.num_levels_for_key(key, layout) {
                for sym in keymap.key_get_syms_by_level(key, layout, level) {
                    let entry = keycodes.entry(sym.raw()).or_insert((code, level));
                    if rank((code, level)) < rank(*entry) {
                        *entry = (code, level);
                    }
                }
            }
        }
    }
    keycodes
}

/// One key transition for the compositor, with the modifier state that follows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Sent {
    code: u32,
    down: bool,
    depressed: u32,
    latched: u32,
    locked: u32,
    layout: u32,
}

/// A modifier a key's level is reached by: its bit in the modifier mask and the
/// keys that set it, the one pressed for a key first.
#[derive(Clone)]
struct LevelModifier {
    mask: u32,
    codes: Vec<u32>,
}

/// The client's keysyms turned into the key transitions the compositor is sent.
struct Keys {
    context: xkb::Context,
    /// The configured keymap as text, which every keymap with characters bound
    /// to spare keys is made from.
    base: String,
    /// The keymap the compositor has, or is about to be given.
    keymap: xkb::Keymap,
    modifiers: Modifiers,
    /// Keysym → the keycode (and level) that produces it, preferring level 0.
    keycodes: HashMap<u32, (u32, u32)>,
    /// Shift, and the level-three shift AltGr is, where the keymap has them.
    levels: Vec<LevelModifier>,
    /// The configured keymap's keys that type nothing, by keycode and name, for
    /// a character it has no key for.
    spares: Vec<(u32, String)>,
    /// The characters bound to spares, keycode and keysym, the least recently
    /// typed first.
    bound: Vec<(u32, u32)>,
    /// A keymap the compositor has yet to be given, before the keys that need it.
    upload: Option<String>,
    /// The keycodes the clients hold between them, each with the keysym it went
    /// down for: a keysym's release lets go of the key its press went down on,
    /// whatever the keymap has said since.
    held: HashMap<u32, u32>,
    /// The keycodes each desk's client holds.
    owners: [HashSet<u32>; 2],
    /// Keys pressed with their level corrected around them.
    fixes: HashMap<u32, Fix>,
    /// The transitions of the call under way.
    sent: Vec<Sent>,
}

pub struct Input {
    keyboard: ZwpVirtualKeyboardV1,
    /// Each desk's pointer, while a client is on an output.
    pointers: [Option<Pointer>; 2],
    /// The desk whose client last put the seat's one cursor where it is, which
    /// both desks' pointers move.
    cursor: Option<usize>,
    keys: Keys,
    started: Instant,
}

/// A desk's virtual pointer.
struct Pointer {
    pointer: ZwlrVirtualPointerV1,
    /// The client's RFB button mask.
    buttons: u8,
    /// What its last motion was aimed at, on the output it is on.
    aimed: Option<(u32, u32)>,
}

/// A box in the layout: its position and size in the layout's units.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// An output as a motion meets it: its box in the layout, as xdg-output has
/// it from the compositor, which is the box wlroots lays it out as -- its
/// pixels over its scale, truncated (`wlr_output_effective_resolution`); its
/// size in its pixels, upright, which a resize gives before the framebuffer
/// follows; its transform; and the box of the whole layout, the union of
/// every output's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub logical: Rect,
    pub size: (u16, u16),
    pub transform: Transform,
    pub layout: Rect,
}

/// The absolute motion for a position (x, y) of `extent` on the output
/// `placement` describes: each axis as a numerator over [`EXTENT`] of the
/// layout's box, which wlroots spreads a pointer made with no output over
/// (`wlr_cursor_absolute_to_layout_coords`), or `None` for a layout or an
/// output of no size.
///
/// The framebuffer is the output's buffer, as screencopy gives it, so a motion
/// is in the output's untransformed orientation, and is turned by the output's
/// transform here the way wlroots turns a pointer's that is mapped to an
/// output (`apply_output_transform` in `wlr_cursor.c`), and leaves one's that
/// is not. The extent is spread over the output as it is, which a resize makes
/// another size until the framebuffer follows, and the output's pixels are
/// spread over its box, as wlroots spreads a pointer's mapped to the output.
/// A position past the extent, which the page sends for a drag past the tab's
/// edge, is a place in the layout at the same pitch past the box, and it is
/// held on a box: the output's own, or with `beyond`, the boxes of the outputs
/// a drag may cross to, whichever of them is nearest it, the output's own
/// where two are as near. So with none beyond it is held at the output's
/// edge, and with one it lands on that output where it lies on it. A position
/// on the framebuffer is never another output's. It is held
/// within the box as wlroots holds a point it puts on an output: [`EDGE`]
/// short of the far edges, since a point on the edge two outputs share is the
/// next one's. At a whole scale that is the pixel's own place; a fractional
/// one, whose pixels run past the box they truncate to, lands a motion short
/// of its pixel by up to two, as the pointer mapped to the output did. The
/// numerator is the least whose place, as wlroots computes it in the same
/// arithmetic, is not short of the pixel's: a client is sent the place to
/// 1/256 of a unit and Chromium floors it, so one a hair under the integer is
/// a pixel back, where one a hair over is the pixel itself; and it is moved a
/// part back where that put the place outside the box.
fn aim(
    x: i32,
    y: i32,
    extent: (u16, u16),
    placement: &Placement,
    beyond: &[Rect],
) -> Option<(u32, u32)> {
    let (w, h) = (i64::from(extent.0.max(1)), i64::from(extent.1.max(1)));
    let (x, y) = (i64::from(x), i64::from(y));
    // Each upright axis as a fraction of the output: numerator, denominator.
    let (across, down) = match placement.transform {
        Transform::_90 => ((h - y, h), (x, w)),
        Transform::_180 => ((w - x, w), (h - y, h)),
        Transform::_270 => ((y, h), (w - x, w)),
        Transform::Flipped => ((w - x, w), (y, h)),
        Transform::Flipped90 => ((y, h), (x, w)),
        Transform::Flipped180 => ((x, w), (h - y, h)),
        Transform::Flipped270 => ((h - y, h), (w - x, w)),
        _ => ((x, w), (y, h)),
    };
    let (logical, layout) = (placement.logical, placement.layout);
    if logical.width <= 0 || logical.height <= 0 || layout.width <= 0 || layout.height <= 0 {
        return None;
    }
    // How far into the output's box the position is, in the layout's units.
    let into = |(at, of): (i64, i64), pixels: u16, units: i32| {
        let pixel = at as f64 * f64::from(pixels) / of as f64;
        pixel * f64::from(units) / f64::from(pixels.max(1))
    };
    let into = (
        into(across, placement.size.0, logical.width),
        into(down, placement.size.1, logical.height),
    );
    // The same from a box's own corner, and how far that is from the box.
    let from = |held: &Rect| {
        (
            f64::from(logical.x - held.x) + into.0,
            f64::from(logical.y - held.y) + into.1,
        )
    };
    let away = |held: &Rect| {
        let off = |at: f64, units: i32| at - at.clamp(0.0, f64::from(units) - EDGE);
        let (x, y) = from(held);
        off(x, held.width).powi(2) + off(y, held.height).powi(2)
    };
    // A position on the framebuffer is its own output's, whatever its place:
    // an axis the transform reverses puts the first column or row at the far
    // edge, which is the next output's.
    let on_it = (0..w).contains(&x) && (0..h).contains(&y);
    let held = beyond
        .iter()
        .filter(|held| !on_it && held.width > 0 && held.height > 0)
        .fold(&logical, |nearest, held| {
            if away(held) < away(nearest) {
                held
            } else {
                nearest
            }
        });
    let axis = |into: f64, (box_at, units): (i32, i32), (layout_at, layout_size): (i32, i32)| {
        let (box_at, far) = (f64::from(box_at), f64::from(units) - EDGE);
        let place = box_at + into.clamp(0.0, far);
        let (layout_at, layout_size) = (f64::from(layout_at), f64::from(layout_size));
        // What wlroots makes of a numerator, in its own arithmetic.
        let lands = |n: u32| layout_size * (f64::from(n) / f64::from(EXTENT)) + layout_at;
        let mut n = ((place - layout_at) / layout_size * f64::from(EXTENT))
            .ceil()
            .clamp(0.0, f64::from(EXTENT)) as u32;
        while n < EXTENT && lands(n) < place {
            n += 1;
        }
        while n > 0 && lands(n) > box_at + far {
            n -= 1;
        }
        n
    };
    let into = from(held);
    Some((
        axis(into.0, (held.x, held.width), (layout.x, layout.width)),
        axis(into.1, (held.y, held.height), (layout.y, layout.height)),
    ))
}

impl Keys {
    fn new(context: xkb::Context, keymap: xkb::Keymap) -> Self {
        let keycodes = resolve(&keymap);
        debug!("keymap resolves {} keysyms", keycodes.len());
        let codes_of = |sym: u32| -> Vec<u32> {
            let mut codes: Vec<u32> = (keymap.min_keycode().raw()..=keymap.max_keycode().raw())
                .filter(|&code| {
                    let key = xkb::Keycode::new(code);
                    keymap.num_layouts_for_key(key) > 0
                        && keymap
                            .key_get_syms_by_level(key, 0, 0)
                            .iter()
                            .any(|s| s.raw() == sym)
                })
                .collect();
            // The keycode the keymap resolves the keysym to first: Left Shift,
            // and the right Alt key where that is AltGr.
            if let Some(&(first, _)) = keycodes.get(&sym) {
                codes.sort_by_key(|&code| code != first);
            }
            if let Some(at) = codes
                .iter()
                .position(|&code| keymap.key_get_name(xkb::Keycode::new(code)) == Some("RALT"))
            {
                codes.swap(0, at);
            }
            codes
        };
        let mut shift_all = codes_of(XK_SHIFT_L);
        if shift_all.is_empty() {
            warn!("the keymap has no Shift key: case cannot be corrected");
        }
        for code in codes_of(XK_SHIFT_R) {
            if !shift_all.contains(&code) {
                shift_all.push(code);
            }
        }
        let levels = [shift_all, codes_of(XK_ISO_LEVEL3_SHIFT)]
            .into_iter()
            .filter_map(|codes| {
                let mut state = xkb::State::new(&keymap);
                state.update_key(xkb::Keycode::new(*codes.first()?), xkb::KeyDirection::Down);
                let mask = state.serialize_mods(xkb::STATE_MODS_DEPRESSED);
                (mask != 0).then_some(LevelModifier { mask, codes })
            })
            .collect();
        let spares: Vec<(u32, String)> = (keymap.min_keycode().raw().max(EVDEV_OFFSET + 1)
            ..=keymap.max_keycode().raw().min(SPARE_MAX))
            .filter_map(|code| {
                let key = xkb::Keycode::new(code);
                let name = keymap.key_get_name(key)?;
                let empty = (0..keymap.num_layouts_for_key(key)).all(|layout| {
                    (0..keymap.num_levels_for_key(key, layout))
                        .all(|level| keymap.key_get_syms_by_level(key, layout, level).is_empty())
                });
                empty.then(|| (code, name.to_owned()))
            })
            .collect();
        debug!(
            "{} spare keys for characters the keymap has no key for",
            spares.len()
        );
        Self {
            context,
            base: keymap.get_as_string(xkb::KEYMAP_FORMAT_TEXT_V1),
            modifiers: Modifiers::new(&keymap),
            keymap,
            keycodes,
            levels,
            spares,
            bound: Vec::new(),
            upload: None,
            held: HashMap::new(),
            owners: Default::default(),
            fixes: HashMap::new(),
            sent: Vec::new(),
        }
    }

    /// The keycode and level that type `keysym`: the keymap's, or, for a
    /// character it has no key for, a spare key bound to it on its press. A
    /// character whose only key is past [`SPARE_MAX`] is bound too, so an X11
    /// client is given it as well, and typed on that key where no spare is free.
    fn lookup(&mut self, keysym: u32, down: bool) -> Option<(u32, u32)> {
        let found = self.keycodes.get(&keysym).copied();
        if let Some(found) = found
            && (found.0 <= SPARE_MAX || !down || !is_character(keysym))
        {
            if let Some(at) = self.bound.iter().position(|&(code, _)| code == found.0) {
                let typed = self.bound.remove(at);
                self.bound.push(typed);
            }
            return Some(found);
        }
        if !down || !is_character(keysym) {
            return None;
        }
        self.bind(keysym).or(found)
    }

    /// Bind a character to a spare key: one free, or the one typed least
    /// recently and not down. The keymap is made again with every binding, and
    /// the compositor is given it before the key.
    fn bind(&mut self, keysym: u32) -> Option<(u32, u32)> {
        let free = self
            .spares
            .iter()
            .map(|&(code, _)| code)
            .find(|code| !self.bound.iter().any(|(bound, _)| bound == code));
        let code = match free {
            Some(code) => code,
            None => {
                let at = self
                    .bound
                    .iter()
                    .position(|(code, _)| !self.modifiers.down.contains(code));
                let Some(at) = at else {
                    warn!("no spare key is free for keysym {keysym:#x}; dropped");
                    return None;
                };
                self.bound.remove(at).0
            }
        };
        self.bound.push((code, keysym));
        let made = self.with_bindings().and_then(|text| {
            let keymap = xkb::Keymap::new_from_string(
                &self.context,
                text.clone(),
                xkb::KEYMAP_FORMAT_TEXT_V1,
                xkb::KEYMAP_COMPILE_NO_FLAGS,
            )?;
            Some((text, keymap))
        });
        let Some((text, keymap)) = made else {
            warn!("the keymap does not compile with keysym {keysym:#x} bound; dropped");
            self.bound.pop();
            return None;
        };
        let types = keymap
            .key_get_syms_by_level(xkb::Keycode::new(code), 0, 0)
            .iter()
            .any(|sym| sym.raw() == keysym);
        if !types {
            warn!("keycode {code} does not type keysym {keysym:#x} once bound; dropped");
            self.bound.pop();
            return None;
        }
        let keycodes = resolve(&keymap);
        debug!("keysym {keysym:#x} has no key; bound to keycode {code}");
        self.modifiers = self.modifiers.on(&keymap);
        self.keymap = keymap;
        self.keycodes = keycodes;
        self.upload = Some(text);
        Some((code, 0))
    }

    /// The configured keymap with every binding added to its symbols.
    fn with_bindings(&self) -> Option<String> {
        let symbols = self.base.find("xkb_symbols")?;
        let end = symbols + self.base[symbols..].find("\n};")?;
        let mut text = self.base[..end].to_owned();
        for &(code, keysym) in &self.bound {
            let (_, name) = self.spares.iter().find(|(spare, _)| *spare == code)?;
            let sym = xkb::keysym_get_name(xkb::Keysym::new(keysym));
            text.push_str(&format!("\n\tkey <{name}> {{ [ {sym} ] }};"));
        }
        text.push_str(&self.base[end..]);
        Some(text)
    }

    /// A KeyEvent, as the transitions to send for it, from the one client.
    #[cfg(test)]
    fn key(&mut self, keysym: u32, down: bool) -> Vec<Sent> {
        if down {
            self.press(keysym);
        } else {
            self.let_go(keysym);
        }
        std::mem::take(&mut self.sent)
    }

    /// The keycode a held keysym went down on.
    fn held_code(&self, keysym: u32) -> Option<u32> {
        self.held
            .iter()
            .find_map(|(&code, &sym)| (sym == keysym).then_some(code))
    }

    /// Press the key that types `keysym`, and say which.
    ///
    /// A character the keymap's key cannot type at any level -- one only an
    /// inactive layout of the keymap has -- is typed on a spare key instead. A
    /// keycode another keysym holds at another level -- a US client's @ and q,
    /// on a German keymap's Q -- goes up for it and down again at its level.
    fn press(&mut self, keysym: u32) -> Option<u32> {
        // A repeat sends nothing: see [`Keys::send_key`].
        if let Some(code) = self.held_code(keysym) {
            return Some(code);
        }
        let Some((mut code, _)) = self.lookup(keysym, true) else {
            warn!("no key produces keysym {keysym:#x}; dropped");
            return None;
        };
        if is_character(keysym) && self.level_for(code, keysym).is_none() {
            let bound = self.bound.iter().position(|&(_, sym)| sym == keysym);
            let spare = match bound {
                Some(at) => {
                    let typed = self.bound.remove(at);
                    self.bound.push(typed);
                    Some(typed.0)
                }
                None => self.bind(keysym).map(|(spare, _)| spare),
            };
            if let Some(spare) = spare {
                code = spare;
            }
        }
        if self.held.insert(code, keysym).is_some() {
            self.release(code);
        }
        self.fix_level(code, keysym);
        self.send_key(code, true);
        Some(code)
    }

    /// Let go of the key a keysym went down on.
    fn let_go(&mut self, keysym: u32) {
        match self.held_code(keysym) {
            Some(code) => self.let_go_code(code),
            // A release of something the client does not hold, which is still
            // a key to let go of when a correction left it down, unless another
            // keysym holds it now.
            None => {
                if let Some((code, _)) = self.lookup(keysym, false)
                    && !self.held.contains_key(&code)
                {
                    self.send_key(code, false);
                }
            }
        }
    }

    fn let_go_code(&mut self, code: u32) {
        if self.held.remove(&code).is_some() {
            self.release(code);
        } else {
            self.send_key(code, false);
        }
    }

    /// A desk's KeyEvent. The keyboard is one for both desks, so a key goes up
    /// only once neither client holds it: a release from one, of a key the
    /// other holds, is the other's to send.
    ///
    /// Two desks holding different characters on one keycode at once -- @ on
    /// one, q on the other, a German keymap's Q both -- is not followed: the
    /// second takes the key over, and the key stays down once both let go until
    /// a desk leaves. One person's one keyboard types into one desk at a time.
    fn desk_key(&mut self, desk: usize, keysym: u32, down: bool) -> Vec<Sent> {
        if down {
            if let Some(code) = self.press(keysym) {
                self.owners[desk].insert(code);
            }
        } else {
            if let Some(code) = self.held_code(keysym) {
                self.owners[desk].remove(&code);
                if self.owned(code) {
                    return std::mem::take(&mut self.sent);
                }
            }
            self.let_go(keysym);
        }
        std::mem::take(&mut self.sent)
    }

    fn owned(&self, code: u32) -> bool {
        self.owners.iter().any(|held| held.contains(&code))
    }

    /// Let go of every key a desk's client left held, but for those the other
    /// desk's holds too.
    fn desk_left(&mut self, desk: usize) -> Vec<Sent> {
        for code in std::mem::take(&mut self.owners[desk]) {
            if !self.owned(code) {
                self.let_go_code(code);
            }
        }
        // With nobody holding a key, what a correction left down goes too.
        if self.owners.iter().all(HashSet::is_empty) {
            return self.release_all();
        }
        std::mem::take(&mut self.sent)
    }

    /// Press or let go of Shift and the level-three shift so that `code` types
    /// `keysym`. A character names what was typed, not the modifiers it was
    /// typed with: the client resolved its own Shift, Caps Lock and AltGr
    /// before sending `A` or `€`, and the keycode that types `€` here is the
    /// one that types `e`. So the level that types it is found by trying each
    /// way of holding the two in the state the compositor will see, the one
    /// that changes the fewest taken, and the rest of what is held -- Control,
    /// Alt -- left as it is.
    ///
    /// Only a character has a level to decide. Tab is level 0 of the key whose
    /// level 1 is ISO_Left_Tab, and a browser reports "Tab" for both, so a
    /// client sending Tab with Shift held would otherwise have its Shift let go
    /// and type a plain Tab. Such a keysym is sent on its keycode as it is.
    fn fix_level(&mut self, code: u32, keysym: u32) {
        if !is_character(keysym) {
            return;
        }
        match self.level_for(code, keysym) {
            Some(wanted) => self.apply_level(code, keysym, wanted),
            None => debug!(
                "no level of keycode {code} types keysym {keysym:#x} with Shift and the level-three shift alone; sending the keycode as it is"
            ),
        }
    }

    /// Which of Shift and the level-three shift to hold, as bits of
    /// `self.levels`, for `code` to type `keysym`: the way that changes the
    /// fewest of what is held, or none where no way types it.
    fn level_for(&self, code: u32, keysym: u32) -> Option<usize> {
        let key = xkb::Keycode::new(code);
        let types = |state: &xkb::State| state.key_get_syms(key).iter().any(|s| s.raw() == keysym);
        let state = &self.modifiers.state;
        let depressed = state.serialize_mods(xkb::STATE_MODS_DEPRESSED);
        let latched = state.serialize_mods(xkb::STATE_MODS_LATCHED);
        let locked = state.serialize_mods(xkb::STATE_MODS_LOCKED);
        let layout = state.serialize_layout(xkb::STATE_LAYOUT_EFFECTIVE);
        let levels = &self.levels;
        let held = |wanted: usize, at: usize| wanted & (1 << at) != 0;
        (0..1usize << levels.len())
            .filter(|&wanted| {
                let mut mask = depressed;
                for (at, level) in levels.iter().enumerate() {
                    if held(wanted, at) {
                        mask |= level.mask;
                    } else {
                        mask &= !level.mask;
                    }
                }
                let mut scratch = xkb::State::new(&self.keymap);
                scratch.update_mask(mask, latched, locked, 0, 0, layout);
                types(&scratch)
            })
            .min_by_key(|&wanted| {
                levels
                    .iter()
                    .enumerate()
                    .filter(|&(at, level)| held(wanted, at) != (depressed & level.mask != 0))
                    .count()
            })
    }

    fn apply_level(&mut self, code: u32, keysym: u32, wanted: usize) {
        let depressed = self
            .modifiers
            .state
            .serialize_mods(xkb::STATE_MODS_DEPRESSED);
        let levels = self.levels.clone();
        let held = |wanted: usize, at: usize| wanted & (1 << at) != 0;
        let mut fix = Fix::default();
        for (at, level) in levels.iter().enumerate() {
            let on = depressed & level.mask != 0;
            if held(wanted, at) && !on {
                let modifier = level.codes[0];
                debug!(
                    "keysym {keysym:#x} needs keycode {modifier} with keycode {code}; pressing it"
                );
                self.send_key(modifier, true);
                fix.pressed.push(modifier);
            } else if !held(wanted, at) && on {
                for &modifier in &level.codes {
                    if self.modifiers.down.contains(&modifier) {
                        debug!(
                            "keysym {keysym:#x} needs keycode {code} without keycode {modifier}; letting go of it"
                        );
                        self.send_key(modifier, false);
                        fix.released.push(modifier);
                    }
                }
            }
        }
        if !fix.pressed.is_empty() || !fix.released.is_empty() {
            self.fixes.insert(code, fix);
        }
    }

    /// A key the client let go of, or lost by leaving.
    ///
    /// A modifier pressed for a key is the client's own once the client presses
    /// that key itself, and is then left down for the client to let go of. A
    /// modifier the client lets go of is one a key's fix no longer holds either,
    /// so it goes up there and then, and not a second time with the key.
    fn release(&mut self, code: u32) {
        for fix in self.fixes.values_mut() {
            fix.pressed.retain(|&pressed| pressed != code);
        }
        self.send_key(code, false);
        if let Some(fix) = self.fixes.remove(&code) {
            for pressed in fix.pressed {
                if !self.held.contains_key(&pressed) {
                    self.send_key(pressed, false);
                }
            }
            for released in fix.released {
                if self.held.contains_key(&released) {
                    self.send_key(released, true);
                }
            }
        }
    }

    /// A keycode going down or coming up, and nothing else: a press of a key
    /// the compositor has down is not sent.
    ///
    /// A client repeats a held key as presses -- RFB has no other way to say
    /// it, and a browser repeats a held modifier like any key -- and a Wayland
    /// client repeats what it is given by itself, so the compositor needs none
    /// of them. Sway takes each for a key of its own: it keeps the keys it has
    /// been told are down in a table of 32, a held Shift fills that in a
    /// second, and the key pressed next is then left out of it -- no binding
    /// matches it, and its release is never passed to the application, which
    /// goes on repeating it.
    fn send_key(&mut self, code: u32, down: bool) {
        if !self.modifiers.key(code, down) {
            return;
        }
        let state = &self.modifiers.state;
        self.sent.push(Sent {
            code,
            down,
            depressed: state.serialize_mods(xkb::STATE_MODS_DEPRESSED),
            latched: state.serialize_mods(xkb::STATE_MODS_LATCHED),
            locked: state.serialize_mods(xkb::STATE_MODS_LOCKED),
            layout: state.serialize_layout(xkb::STATE_LAYOUT_EFFECTIVE),
        });
    }

    /// Let go of every key the client left held.
    fn release_all(&mut self) -> Vec<Sent> {
        for code in std::mem::take(&mut self.held).into_keys() {
            self.release(code);
        }
        std::mem::take(&mut self.sent)
    }
}

impl Input {
    pub fn new(
        qh: &QueueHandle<Compositor>,
        keyboards: &ZwpVirtualKeyboardManagerV1,
        seat: &WlSeat,
        xkb_config: &Xkb,
    ) -> anyhow::Result<Self> {
        let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
        let options = if xkb_config.options.is_empty() {
            None
        } else {
            Some(xkb_config.options.clone())
        };
        let keymap = xkb::Keymap::new_from_names(
            &context,
            &xkb_config.rules,
            &xkb_config.model,
            &xkb_config.layout,
            &xkb_config.variant,
            options,
            xkb::KEYMAP_COMPILE_NO_FLAGS,
        )
        .ok_or_else(|| anyhow::anyhow!("no keymap compiles from {xkb_config:?}"))?;

        let keys = Keys::new(context, keymap);
        let keyboard = keyboards.create_virtual_keyboard(seat, qh, ());
        upload(&keyboard, &keys.base)?;

        Ok(Self {
            keyboard,
            pointers: [None, None],
            cursor: None,
            keys,
            started: Instant::now(),
        })
    }

    fn time(&self) -> u32 {
        self.started.elapsed().as_millis() as u32
    }

    pub fn key(&mut self, desk: usize, keysym: u32, down: bool) {
        let sent = self.keys.desk_key(desk, keysym, down);
        // A character bound to a spare key: the keymap that has it goes first.
        if let Some(text) = self.keys.upload.take()
            && let Err(err) = upload(&self.keyboard, &text)
        {
            warn!("the keymap with a character bound could not be given: {err:#}");
        }
        self.send_keys(&sent);
    }

    fn send_keys(&mut self, sent: &[Sent]) {
        let time = self.time();
        for key in sent {
            self.keyboard
                .key(time, key.code - EVDEV_OFFSET, u32::from(key.down));
            self.keyboard
                .modifiers(key.depressed, key.latched, key.locked, key.layout);
        }
    }

    /// Press and release the buttons that changed, without a frame.
    fn set_buttons(pointer: &ZwlrVirtualPointerV1, time: u32, before: u8, after: u8) {
        for (bit, code) in [(1u8, BTN_LEFT), (2, BTN_MIDDLE), (4, BTN_RIGHT)] {
            let now = after & bit != 0;
            if now != (before & bit != 0) {
                pointer.button(
                    time,
                    code,
                    if now {
                        wl_pointer::ButtonState::Pressed
                    } else {
                        wl_pointer::ButtonState::Released
                    },
                );
            }
        }
    }

    /// A PointerEvent: position in framebuffer pixels, upright, and the RFB
    /// button mask, onto the desk's output as it is laid out now ([`aim`]),
    /// or, for the pointer message, whose position may lie past the
    /// framebuffer, onto whichever of that output and those `beyond` it is
    /// nearest, on the desk's own pointer, with what it holds still held: the
    /// seat has one cursor, and the compositor's move or drag follows it.
    /// With nothing to aim at, before the layout is known, a press or a notch
    /// would land wherever the cursor is, so only the buttons let go go.
    pub fn pointer(
        &mut self,
        desk: usize,
        buttons: u8,
        (x, y): (i32, i32),
        extent: (u16, u16),
        placement: Option<&Placement>,
        beyond: &[Rect],
    ) {
        let time = self.time();
        let Some(Pointer {
            pointer,
            buttons: held,
            aimed,
        }) = &mut self.pointers[desk]
        else {
            return;
        };
        let Some((ax, ay)) = placement.and_then(|placement| aim(x, y, extent, placement, beyond))
        else {
            debug!("desk {desk}: motion to {x},{y} with no layout to aim at: {placement:?}");
            let kept = *held & buttons;
            if kept & 7 != *held & 7 {
                Self::set_buttons(pointer, time, *held & 7, kept & 7);
                pointer.frame();
            }
            *held = kept;
            return;
        };
        trace!(
            "desk {desk}: motion to {x},{y} of {}x{}, aimed at {ax},{ay} of {EXTENT}",
            extent.0, extent.1
        );
        pointer.motion_absolute(time, ax, ay, EXTENT, EXTENT);
        *aimed = Some((ax, ay));
        let previous = std::mem::replace(held, buttons);
        Self::set_buttons(pointer, time, previous & 7, buttons & 7);
        // Wheel "buttons" scroll on the press; the release carries nothing.
        for (bit, axis, direction) in [
            (8u8, wl_pointer::Axis::VerticalScroll, -1.0),
            (16, wl_pointer::Axis::VerticalScroll, 1.0),
            (32, wl_pointer::Axis::HorizontalScroll, -1.0),
            (64, wl_pointer::Axis::HorizontalScroll, 1.0),
        ] {
            if buttons & bit != 0 && previous & bit == 0 {
                pointer.axis_source(wl_pointer::AxisSource::Wheel);
                pointer.axis_discrete(time, axis, WHEEL_STEP * direction, direction as i32);
            }
        }
        pointer.frame();
        self.cursor = Some(desk);
    }

    /// A Scroll: a distance in the output's logical pixels, the units an axis
    /// is in, positive rightward and downward, where the pointer is. It goes to
    /// the compositor as a continuous source: a distance the applications
    /// spend as it is, the way they spend a touchpad's, rather than a count of
    /// notches. The cursor is the seat's, which the other desk may have moved
    /// since, so it is first put back where this desk's client last put it,
    /// and the scroll is dropped where it has put it nowhere on its output yet.
    pub fn scroll(&mut self, desk: usize, dx: i16, dy: i16) {
        if dx == 0 && dy == 0 {
            return;
        }
        let time = self.time();
        let Some(Pointer { pointer, aimed, .. }) = &self.pointers[desk] else {
            return;
        };
        if self.cursor != Some(desk) {
            let Some((ax, ay)) = *aimed else {
                debug!("desk {desk}: a scroll before any motion on its output, dropped");
                return;
            };
            pointer.motion_absolute(time, ax, ay, EXTENT, EXTENT);
        }
        pointer.axis_source(wl_pointer::AxisSource::Continuous);
        for (axis, pixels) in [
            (wl_pointer::Axis::VerticalScroll, dy),
            (wl_pointer::Axis::HorizontalScroll, dx),
        ] {
            if pixels != 0 {
                pointer.axis(time, axis, f64::from(pixels));
            }
        }
        pointer.frame();
        self.cursor = Some(desk);
    }

    /// Give a desk a pointer, if it has none, and let go of whatever its
    /// client holds: the client is on an output, at first or after it asked
    /// for another, and a press does not carry over to the new one. The
    /// pointer is made with no output, so the compositor binds it to none and
    /// has nothing to lose; its motions say where on the layout ([`aim`]).
    pub fn point(
        &mut self,
        desk: usize,
        qh: &QueueHandle<Compositor>,
        pointers: &ZwlrVirtualPointerManagerV1,
        seat: &WlSeat,
    ) {
        self.release_all(desk);
        self.leave_cursor(desk);
        match &mut self.pointers[desk] {
            Some(Pointer { aimed, .. }) => *aimed = None,
            None => {
                let pointer = pointers.create_virtual_pointer(Some(seat), qh, ());
                self.pointers[desk] = Some(Pointer {
                    pointer,
                    buttons: 0,
                    aimed: None,
                });
            }
        }
    }

    /// The desk's client no longer says where the cursor is.
    fn leave_cursor(&mut self, desk: usize) {
        if self.cursor == Some(desk) {
            self.cursor = None;
        }
    }

    /// Take a desk's pointer away, with everything its client held.
    pub fn unpoint(&mut self, desk: usize) {
        self.release_all(desk);
        self.leave_cursor(desk);
        if let Some(Pointer { pointer, .. }) = self.pointers[desk].take() {
            pointer.destroy();
        }
    }

    /// Let go of everything a desk's client left held.
    pub fn release_all(&mut self, desk: usize) {
        let time = self.time();
        let sent = self.keys.desk_left(desk);
        self.send_keys(&sent);
        if let Some(Pointer {
            pointer, buttons, ..
        }) = &mut self.pointers[desk]
        {
            let before = std::mem::take(buttons) & 7;
            if before != 0 {
                Self::set_buttons(pointer, time, before, 0);
                pointer.frame();
            }
        }
    }
}

wayland_client::delegate_noop!(Compositor: ignore ZwpVirtualKeyboardManagerV1);
wayland_client::delegate_noop!(Compositor: ignore ZwpVirtualKeyboardV1);
wayland_client::delegate_noop!(Compositor: ignore ZwlrVirtualPointerManagerV1);
wayland_client::delegate_noop!(Compositor: ignore ZwlrVirtualPointerV1);

#[cfg(test)]
mod tests {
    use xkbcommon::xkb;

    use wayland_client::protocol::wl_output::Transform;

    use super::{
        EDGE, EVDEV_OFFSET, EXTENT, Keys, Modifiers, Placement, Rect, SPARE_MAX, Sent,
        XK_ISO_LEVEL3_SHIFT, aim, is_character,
    };
    use crate::shared::{BESIDE, FIRST};

    /// The evdev codes of Left Shift, Left Control, Left Alt and Left Meta.
    const MODIFIER_KEYS: [u32; 4] = [42, 29, 56, 125];

    /// The keycodes of Left Shift, Tab and A, and Shift's bit in the modifier mask.
    const SHIFT: u32 = 42 + EVDEV_OFFSET;
    const TAB: u32 = 15 + EVDEV_OFFSET;
    const A: u32 = 30 + EVDEV_OFFSET;
    const SHIFT_MASK: u32 = 1;
    const XK_SHIFT_L: u32 = 0xffe1;
    const XK_TAB: u32 = 0xff09;
    const XK_UPPER_A: u32 = 0x41;

    fn keymap() -> xkb::Keymap {
        keymap_of(&xkb::Context::new(xkb::CONTEXT_NO_FLAGS), "us")
    }

    fn keymap_of(context: &xkb::Context, layout: &str) -> xkb::Keymap {
        xkb::Keymap::new_from_names(
            context,
            "",
            "",
            layout,
            "",
            None,
            xkb::KEYMAP_COMPILE_NO_FLAGS,
        )
        .unwrap_or_else(|| panic!("the {layout} layout compiles"))
    }

    /// The keys of a layout, as the configuration names it.
    fn keys_on(layout: &str) -> Keys {
        let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
        let keymap = keymap_of(&context, layout);
        Keys::new(context, keymap)
    }

    /// The keycode a keymap's key is named by.
    fn code(keys: &Keys, name: &str) -> u32 {
        keys.keymap
            .key_by_name(name)
            .unwrap_or_else(|| panic!("<{name}> is a key"))
            .raw()
    }

    /// The keysym the keycode types on the keymap the compositor was last
    /// given, with no modifier held.
    fn typed_on(text: &str, code: u32) -> Vec<u32> {
        let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
        let keymap = xkb::Keymap::new_from_string(
            &context,
            text.to_owned(),
            xkb::KEYMAP_FORMAT_TEXT_V1,
            xkb::KEYMAP_COMPILE_NO_FLAGS,
        )
        .expect("the uploaded keymap compiles");
        xkb::State::new(&keymap)
            .key_get_syms(xkb::Keycode::new(code))
            .iter()
            .map(|sym| sym.raw())
            .collect()
    }

    fn modifiers() -> Modifiers {
        Modifiers::new(&keymap())
    }

    /// What reached the compositor: each keycode, its direction, and the
    /// depressed modifiers reported after it.
    fn wire(sent: Vec<Sent>) -> Vec<(u32, bool, u32)> {
        sent.into_iter()
            .map(|key| (key.code, key.down, key.depressed))
            .collect()
    }

    /// Where wlroots puts a numerator over [`EXTENT`] of a layout axis at
    /// `at`, `size` units long: `wlr_cursor_absolute_to_layout_coords`.
    fn lands(n: u32, at: i32, size: i32) -> f64 {
        f64::from(size) * (f64::from(n) / f64::from(EXTENT)) + f64::from(at)
    }

    /// Where wlroots puts the cursor for the motion `aim` sends, in the
    /// layout's units.
    fn placed(x: i32, y: i32, extent: (u16, u16), placement: &Placement) -> (f64, f64) {
        placed_past(x, y, extent, placement, &[])
    }

    /// The same for a position that may cross to the outputs `beyond`.
    fn placed_past(
        x: i32,
        y: i32,
        extent: (u16, u16),
        placement: &Placement,
        beyond: &[Rect],
    ) -> (f64, f64) {
        let (ax, ay) = aim(x, y, extent, placement, beyond).expect("a layout to aim at");
        (
            lands(ax, placement.layout.x, placement.layout.width),
            lands(ay, placement.layout.y, placement.layout.height),
        )
    }

    /// Within a hundred-thousandth of a unit, which a 2^32 extent is well under.
    fn near(got: (f64, f64), want: (f64, f64)) -> bool {
        (got.0 - want.0).abs() < 1e-5 && (got.1 - want.1).abs() < 1e-5
    }

    /// The box `size` pixels at `scale` are laid out as.
    fn laid_out(size: (u16, u16), scale: f64) -> (i32, i32) {
        (
            (f64::from(size.0) / scale).trunc() as i32,
            (f64::from(size.1) / scale).trunc() as i32,
        )
    }

    /// An output of `size` pixels at `scale`, turned by `transform`, at the
    /// layout's origin, with a 1280x720 output at scale 1 to its right.
    fn beside(size: (u16, u16), scale: f64, transform: Transform) -> Placement {
        let (width, height) = laid_out(size, scale);
        Placement {
            logical: Rect {
                x: 0,
                y: 0,
                width,
                height,
            },
            size,
            transform,
            layout: Rect {
                x: 0,
                y: 0,
                width: width + 1280,
                height: height.max(720),
            },
        }
    }

    fn upright(size: (u16, u16)) -> Placement {
        beside(size, 1.0, Transform::Normal)
    }

    #[test]
    fn a_motion_lands_on_its_pixel_with_the_extent_spread_over_the_output() {
        assert!(near(
            placed(349, 16, (1920, 928), &upright((1920, 928))),
            (349.0, 16.0)
        ));
        assert!(near(
            placed(0, 0, (1920, 928), &upright((1920, 928))),
            (0.0, 0.0)
        ));
        assert!(near(
            placed(1919, 927, (1920, 928), &upright((1920, 928))),
            (1919.0, 927.0)
        ));
        // The output resized to 1789x903, the framebuffer still the old size.
        assert!(near(
            placed(349, 16, (1920, 928), &upright((1789, 903))),
            (349.0 * 1789.0 / 1920.0, 16.0 * 903.0 / 928.0)
        ));
        // Past the edge, held at the far edge, inside it as wlroots keeps a
        // point, and spread over an output grown to twice the size.
        assert!(near(
            placed(4000, 5000, (3456, 1802), &upright((3456, 1802))),
            (3456.0 - EDGE, 1802.0 - EDGE)
        ));
        assert!(near(
            placed(1280, 10, (1280, 720), &upright((2560, 1440))),
            (2560.0 - EDGE, 20.0)
        ));
    }

    #[test]
    fn the_far_edge_is_the_outputs_own_and_not_the_neighbours() {
        let placement = upright((1280, 720));
        let (ax, _) = aim(1280, 360, (1280, 720), &placement, &[]).unwrap();
        let x = lands(ax, 0, 2560);
        assert!(x <= 1280.0 - EDGE && x > 1280.0 - EDGE - 1e-5, "{x}");
        // One part more would be past what wlroots keeps on the output.
        assert!(lands(ax + 1, 0, 2560) > 1280.0 - EDGE);
    }

    #[test]
    fn a_motion_on_the_second_output_is_aimed_past_the_first() {
        // A 1920x1080 output at the origin, the desk's 1280x720 to its right.
        let placement = Placement {
            logical: Rect {
                x: 1920,
                y: 0,
                width: 1280,
                height: 720,
            },
            size: (1280, 720),
            transform: Transform::Normal,
            layout: Rect {
                x: 0,
                y: 0,
                width: 3200,
                height: 1080,
            },
        };
        assert!(near(placed(0, 0, (1280, 720), &placement), (1920.0, 0.0)));
        assert!(near(
            placed(640, 360, (1280, 720), &placement),
            (2560.0, 360.0)
        ));
        assert!(near(
            placed(1279, 719, (1280, 720), &placement),
            (3199.0, 719.0)
        ));
        assert!(near(
            placed(1280, 720, (1280, 720), &placement),
            (3200.0 - EDGE, 720.0 - EDGE)
        ));
        // The layout starting left of the origin, as an output placed there has it.
        let shifted = Placement {
            logical: Rect {
                x: -1280,
                y: -100,
                ..placement.logical
            },
            layout: Rect {
                x: -1280,
                y: -100,
                ..placement.layout
            },
            ..placement
        };
        assert!(near(placed(0, 0, (1280, 720), &shifted), (-1280.0, -100.0)));
        assert!(near(
            placed(640, 360, (1280, 720), &shifted),
            (-640.0, 260.0)
        ));
    }

    #[test]
    fn a_position_past_the_edge_lands_on_the_output_beyond_it() {
        // The desk's 1920x1080 output at the origin, a 1280x720 one to its
        // right, which the other display's client is on.
        let placement = Placement {
            logical: Rect {
                x: 0,
                y: 0,
                width: 1920,
                height: 1080,
            },
            size: (1920, 1080),
            transform: Transform::Normal,
            layout: Rect {
                x: 0,
                y: 0,
                width: 3200,
                height: 1080,
            },
        };
        let right = [Rect {
            x: 1920,
            y: 0,
            width: 1280,
            height: 720,
        }];
        let lands = |x, y| placed_past(x, y, (1920, 1080), &placement, &right);
        // On its own output, as with none beyond.
        assert!(near(lands(700, 300), (700.0, 300.0)));
        assert!(near(lands(1919, 300), (1919.0, 300.0)));
        // The pixel past the last is the next output's first.
        assert!(near(lands(1920, 300), (1920.0, 300.0)));
        assert!(near(lands(2500, 300), (2500.0, 300.0)));
        assert!(near(lands(3199, 719), (3199.0, 719.0)));
        // Past the far edges of the output beyond, held on it.
        assert!(near(lands(5000, 300), (3200.0 - EDGE, 300.0)));
        assert!(near(lands(2400, 730), (2400.0, 720.0 - EDGE)));
        // Below the output beyond, which is the shorter, and nearer the
        // desk's own: held there.
        assert!(near(lands(1930, 900), (1920.0 - EDGE, 900.0)));
        // Where no output is, at the desk's own edge.
        assert!(near(lands(-50, -20), (0.0, 0.0)));
        assert!(near(lands(700, 4000), (700.0, 1080.0 - EDGE)));
        // And with none beyond, as a PointerEvent has it, at the edge.
        assert!(near(
            placed(2500, 300, (1920, 1080), &placement),
            (1920.0 - EDGE, 300.0)
        ));
        // An output that has no box yet is none to land on.
        assert!(near(
            placed_past(2500, 300, (1920, 1080), &placement, &[Rect::default()]),
            (1920.0 - EDGE, 300.0)
        ));
    }

    #[test]
    fn a_position_left_of_the_second_output_lands_on_the_first() {
        // The desk's 1280x720 output right of a 1920x1080 one at the origin.
        let placement = Placement {
            logical: Rect {
                x: 1920,
                y: 0,
                width: 1280,
                height: 720,
            },
            size: (1280, 720),
            transform: Transform::Normal,
            layout: Rect {
                x: 0,
                y: 0,
                width: 3200,
                height: 1080,
            },
        };
        let left = [Rect {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        }];
        let lands = |x, y| placed_past(x, y, (1280, 720), &placement, &left);
        assert!(near(lands(0, 300), (1920.0, 300.0)));
        assert!(near(lands(-1, 300), (1919.0, 300.0)));
        assert!(near(lands(-700, 300), (1220.0, 300.0)));
        assert!(near(lands(-3000, 300), (0.0, 300.0)));
        // Below its own output and left of it, where the taller one is.
        assert!(near(lands(-10, 900), (1910.0, 900.0)));
        // Below its own output alone: held on it.
        assert!(near(lands(400, 900), (2320.0, 720.0 - EDGE)));
    }

    #[test]
    fn a_position_past_the_edge_is_at_the_pitch_of_the_outputs_own_pixels() {
        // The desk's 2560x1440 pixels at scale 2, 1280x720 of the layout, and
        // a 1280x720 output at scale 1 to its right: two pixels past the edge
        // are one unit onto it.
        let scaled = beside((2560, 1440), 2.0, Transform::Normal);
        let right = [Rect {
            x: 1280,
            y: 0,
            width: 1280,
            height: 720,
        }];
        let lands = |x, y| placed_past(x, y, (2560, 1440), &scaled, &right);
        assert!(near(lands(2558, 400), (1279.0, 200.0)));
        assert!(near(lands(2560, 400), (1280.0, 200.0)));
        assert!(near(lands(3000, 400), (1500.0, 200.0)));
        // The framebuffer still 1280x720 while the output is twice that: the
        // extent is spread over the output, and past it at the same pitch.
        assert!(near(
            placed_past(1500, 200, (1280, 720), &scaled, &right),
            (1500.0, 200.0)
        ));
        // Turned a quarter, as Sway's `transform 90` turns it: the bottom of
        // the 1280x720 framebuffer is the right of the upright 720x1280
        // output, so a position below it is on the output to the right.
        let turned = beside((720, 1280), 1.0, Transform::_270);
        let right = [Rect {
            x: 720,
            y: 0,
            width: 1280,
            height: 720,
        }];
        assert!(near(
            placed_past(640, 800, (1280, 720), &turned, &right),
            (800.0, 640.0)
        ));
        assert!(near(
            placed_past(640, 719, (1280, 720), &turned, &right),
            (719.0, 640.0)
        ));
    }

    #[test]
    fn a_position_on_the_framebuffer_stays_on_its_own_output_however_it_is_turned() {
        // A transform that reverses an axis puts the framebuffer's first
        // column or row at the far edge of the box, which is the next
        // output's: a click there is this output's all the same, with an
        // output the drag may cross to on every side.
        for transform in [
            Transform::Normal,
            Transform::_90,
            Transform::_180,
            Transform::_270,
            Transform::Flipped,
            Transform::Flipped90,
            Transform::Flipped180,
            Transform::Flipped270,
        ] {
            let quarter = matches!(
                transform,
                Transform::_90 | Transform::_270 | Transform::Flipped90 | Transform::Flipped270
            );
            let size: (u16, u16) = if quarter { (720, 1280) } else { (1280, 720) };
            let (width, height) = (i32::from(size.0), i32::from(size.1));
            let own = Rect {
                x: 2000,
                y: 2000,
                width,
                height,
            };
            let placement = Placement {
                logical: own,
                size,
                transform,
                layout: Rect {
                    x: 0,
                    y: 0,
                    width: 6000,
                    height: 6000,
                },
            };
            let around = [
                Rect {
                    x: 1000,
                    width: 1000,
                    ..own
                },
                Rect {
                    x: 2000 + width,
                    width: 1000,
                    ..own
                },
                Rect {
                    y: 1000,
                    height: 1000,
                    ..own
                },
                Rect {
                    y: 2000 + height,
                    height: 1000,
                    ..own
                },
            ];
            let on_own = |(x, y): (f64, f64)| {
                (2000.0..2000.0 + f64::from(width)).contains(&x)
                    && (2000.0..2000.0 + f64::from(height)).contains(&y)
            };
            for at in [(0, 0), (1279, 0), (0, 719), (1279, 719), (640, 0), (0, 360)] {
                let placed = placed_past(at.0, at.1, (1280, 720), &placement, &around);
                assert!(on_own(placed), "{transform:?} {at:?}: {placed:?}");
            }
            // And past the framebuffer it is on the output beyond that edge.
            for at in [(-10, 360), (1290, 360), (640, -10), (640, 730)] {
                let placed = placed_past(at.0, at.1, (1280, 720), &placement, &around);
                assert!(!on_own(placed), "{transform:?} {at:?}: {placed:?}");
            }
        }
    }

    #[test]
    fn a_fractional_scale_spreads_the_pixels_over_the_box_it_truncates_to() {
        // 3456 pixels at 2.75 are 1256 layout units, which are 3454 pixels:
        // the pixels are spread over the box, as a pointer mapped to the
        // output spreads them, so a motion lands short of its pixel by up to
        // two, and the far edge is held inside the box. 1802 are 655.
        let fractional = beside((3456, 1802), 2.75, Transform::Normal);
        assert_eq!(
            (fractional.logical.width, fractional.logical.height),
            (1256, 655)
        );
        let (x, y) = placed(2593, 901, (3456, 1802), &fractional);
        assert!(near(
            (x, y),
            (2593.0 * 1256.0 / 3456.0, 901.0 * 655.0 / 1802.0)
        ));
        assert_eq!(((x * 2.75).floor(), (y * 2.75).floor()), (2591.0, 900.0));
        assert!(near(
            placed(3456, 1802, (3456, 1802), &fractional),
            (1256.0 - EDGE, 655.0 - EDGE)
        ));
        // A whole scale divides the pixels exactly, so every one is reached.
        let whole = beside((3456, 1802), 2.0, Transform::Normal);
        assert!(near(
            placed(2593, 901, (3456, 1802), &whole),
            (1296.5, 450.5)
        ));
        assert!(near(
            placed(3455, 1801, (3456, 1802), &whole),
            (1727.5, 900.5)
        ));
    }

    #[test]
    fn a_motion_on_a_turned_output_lands_turned() {
        // Measured on Sway with `transform 90`, which is wl_output's 270: the
        // 1280x720 framebuffer's motions, and where the cursor session put
        // them on the upright 720x1280 output.
        let turned = beside((720, 1280), 1.0, Transform::_270);
        for (sent, want) in [
            ((100, 100), (100.0, 1180.0)),
            ((600, 1000), (720.0 - EDGE, 680.0)),
            ((50, 1200), (720.0 - EDGE, 1230.0)),
            ((700, 20), (20.0, 580.0)),
            ((360, 640), (640.0, 920.0)),
        ] {
            assert!(
                near(placed(sent.0, sent.1, (1280, 720), &turned), want),
                "{sent:?}"
            );
        }
        // Every transform puts the extent's corners on the output's corners.
        let all = [
            Transform::Normal,
            Transform::_90,
            Transform::_180,
            Transform::_270,
            Transform::Flipped,
            Transform::Flipped90,
            Transform::Flipped180,
            Transform::Flipped270,
        ];
        for transform in all {
            let quarter = matches!(
                transform,
                Transform::_90 | Transform::_270 | Transform::Flipped90 | Transform::Flipped270
            );
            let size = if quarter { (720, 1280) } else { (1280, 720) };
            let placement = beside(size, 1.0, transform);
            for corner in [(0, 0), (1280, 0), (0, 720), (1280, 720)] {
                let (x, y) = placed(corner.0, corner.1, (1280, 720), &placement);
                let edge = |at: f64, size: u16| {
                    at.abs() < 1e-5 || (at - (f64::from(size) - EDGE)).abs() < 1e-5
                };
                assert!(
                    edge(x, size.0) && edge(y, size.1),
                    "{transform:?} {corner:?}: {x},{y}"
                );
            }
        }
    }

    #[test]
    fn a_motion_is_never_short_of_its_pixel_as_wlroots_computes_it() {
        // A client is sent the place to 1/256 of a unit and may floor it, so
        // a hair under the integer would be a pixel back: every pixel of a
        // 1400x900 output beside a 1280x720 one lands at or over itself, and
        // under a millionth over.
        let placement = Placement {
            logical: Rect {
                x: 0,
                y: 0,
                width: 1400,
                height: 900,
            },
            size: (1400, 900),
            transform: Transform::Normal,
            layout: Rect {
                x: 0,
                y: 0,
                width: 2680,
                height: 900,
            },
        };
        for x in 0..1400u16 {
            let (lx, ly) = placed(x.into(), (x % 900).into(), (1400, 900), &placement);
            assert!(lx >= f64::from(x) && lx - f64::from(x) < 1e-6, "{x}: {lx}");
            assert!(
                ly >= f64::from(x % 900) && ly - f64::from(x % 900) < 1e-6,
                "{}: {ly}",
                x % 900
            );
        }
        // So is one on the output to the right, from the layout's origin.
        let beside = Placement {
            logical: Rect {
                x: 1400,
                y: 0,
                width: 1280,
                height: 720,
            },
            size: (1280, 720),
            ..placement
        };
        for x in 0..1280u16 {
            let (lx, _) = placed(x.into(), 0, (1280, 720), &beside);
            assert!(
                lx >= 1400.0 + f64::from(x) && lx - 1400.0 - f64::from(x) < 1e-6,
                "{x}: {lx}"
            );
        }
    }

    #[test]
    fn a_layout_or_an_output_of_no_size_gives_nothing_to_aim_at() {
        let mut placement = upright((1280, 720));
        placement.layout.width = 0;
        assert_eq!(aim(640, 360, (1280, 720), &placement, &[]), None);
        let mut placement = upright((1280, 720));
        placement.logical.height = 0;
        assert_eq!(aim(640, 360, (1280, 720), &placement, &[]), None);
    }

    #[test]
    fn a_shift_the_client_takes_over_outlives_the_key_it_was_pressed_for() {
        let mut keys = keys_on("us");
        // `A` with no Shift held, as under Caps Lock: Shift is pressed for it.
        assert_eq!(
            wire(keys.key(XK_UPPER_A, true)),
            [(SHIFT, true, SHIFT_MASK), (A, true, SHIFT_MASK)]
        );
        // The client presses that Shift itself, and it repeats: it is down.
        for _ in 0..3 {
            assert_eq!(wire(keys.key(XK_SHIFT_L, true)), []);
        }
        // Letting go of `A` leaves the Shift the client now holds.
        assert_eq!(wire(keys.key(XK_UPPER_A, false)), [(A, false, SHIFT_MASK)]);
        // So the Tab that follows is Shift+Tab.
        assert_eq!(wire(keys.key(XK_TAB, true)), [(TAB, true, SHIFT_MASK)]);
        assert_eq!(wire(keys.key(XK_TAB, false)), [(TAB, false, SHIFT_MASK)]);
        assert_eq!(wire(keys.key(XK_SHIFT_L, false)), [(SHIFT, false, 0)]);
        assert_eq!(wire(keys.release_all()), []);
    }

    #[test]
    fn a_held_key_is_pressed_once_however_often_the_client_repeats_it() {
        let mut keys = keys_on("us");
        assert_eq!(
            wire(keys.key(XK_SHIFT_L, true)),
            [(SHIFT, true, SHIFT_MASK)]
        );
        // Sway's table of pressed keys holds 32.
        for _ in 0..40 {
            assert_eq!(wire(keys.key(XK_SHIFT_L, true)), []);
        }
        assert_eq!(wire(keys.key(XK_TAB, true)), [(TAB, true, SHIFT_MASK)]);
        for _ in 0..40 {
            assert_eq!(wire(keys.key(XK_TAB, true)), []);
        }
        assert_eq!(wire(keys.key(XK_TAB, false)), [(TAB, false, SHIFT_MASK)]);
        assert_eq!(wire(keys.key(XK_SHIFT_L, false)), [(SHIFT, false, 0)]);
        assert_eq!(wire(keys.release_all()), []);
    }

    #[test]
    fn a_shift_pressed_for_a_key_goes_with_the_key() {
        let mut keys = keys_on("us");
        assert_eq!(
            wire(keys.key(XK_UPPER_A, true)),
            [(SHIFT, true, SHIFT_MASK), (A, true, SHIFT_MASK)]
        );
        assert_eq!(
            wire(keys.key(XK_UPPER_A, false)),
            [(A, false, SHIFT_MASK), (SHIFT, false, 0)]
        );
        assert_eq!(wire(keys.key(XK_TAB, true)), [(TAB, true, 0)]);
    }

    #[test]
    fn a_shift_the_client_took_over_and_let_go_of_goes_up_once() {
        let mut keys = keys_on("us");
        keys.key(XK_UPPER_A, true);
        keys.key(XK_SHIFT_L, true);
        assert_eq!(wire(keys.key(XK_SHIFT_L, false)), [(SHIFT, false, 0)]);
        assert_eq!(wire(keys.key(XK_UPPER_A, false)), [(A, false, 0)]);
    }

    #[test]
    fn a_key_both_desks_hold_goes_up_with_the_last_of_them() {
        let mut keys = keys_on("us");
        assert_eq!(wire(keys.desk_key(FIRST, XK_TAB, true)), [(TAB, true, 0)]);
        // The second press of a key already down is a repeat.
        assert_eq!(wire(keys.desk_key(BESIDE, XK_TAB, true)), []);
        assert_eq!(wire(keys.desk_key(FIRST, XK_TAB, false)), []);
        assert_eq!(
            wire(keys.desk_key(BESIDE, XK_TAB, false)),
            [(TAB, false, 0)]
        );
    }

    #[test]
    fn a_release_from_a_desk_that_never_held_the_key_leaves_the_other_its_key() {
        let mut keys = keys_on("us");
        keys.desk_key(FIRST, XK_SHIFT_L, true);
        assert_eq!(wire(keys.desk_key(BESIDE, XK_SHIFT_L, false)), []);
        assert_eq!(wire(keys.desk_left(BESIDE)), []);
        // The Shift is still down for the client that holds it.
        assert_eq!(
            wire(keys.desk_key(FIRST, XK_TAB, true)),
            [(TAB, true, SHIFT_MASK)]
        );
    }

    #[test]
    fn a_desk_leaving_lets_go_of_what_only_it_held() {
        let mut keys = keys_on("us");
        keys.desk_key(FIRST, XK_SHIFT_L, true);
        keys.desk_key(BESIDE, XK_SHIFT_L, true);
        keys.desk_key(BESIDE, XK_TAB, true);
        assert_eq!(wire(keys.desk_left(BESIDE)), [(TAB, false, SHIFT_MASK)]);
        assert_eq!(wire(keys.desk_left(FIRST)), [(SHIFT, false, 0)]);
    }

    fn depressed(modifiers: &Modifiers) -> u32 {
        modifiers.state.serialize_mods(xkb::STATE_MODS_DEPRESSED)
    }

    #[test]
    fn a_repeated_modifier_is_let_go_by_one_release() {
        for code in MODIFIER_KEYS.map(|evdev| evdev + EVDEV_OFFSET) {
            let mut modifiers = modifiers();
            modifiers.key(code, true);
            let held = depressed(&modifiers);
            assert_ne!(held, 0, "keycode {code} is a modifier");
            for _ in 0..3 {
                modifiers.key(code, true);
                assert_eq!(depressed(&modifiers), held, "keycode {code}");
            }
            modifiers.key(code, false);
            assert_eq!(depressed(&modifiers), 0, "keycode {code}");
        }
    }

    #[test]
    fn a_release_of_a_key_not_down_changes_nothing() {
        for code in MODIFIER_KEYS.map(|evdev| evdev + EVDEV_OFFSET) {
            let mut modifiers = modifiers();
            modifiers.key(code, false);
            assert_eq!(depressed(&modifiers), 0, "keycode {code}");
            modifiers.key(code, true);
            modifiers.key(code, false);
            assert_eq!(depressed(&modifiers), 0, "keycode {code}");
        }
    }

    #[test]
    fn cased_characters_are_corrected() {
        for keysym in [0x61, 0x41, 0x31, 0x21, 0x20, 0xe9, 0x0100_20ac] {
            assert!(is_character(keysym), "{keysym:#x}");
        }
    }

    #[test]
    fn keys_are_sent_as_they_are() {
        // Tab, ISO_Left_Tab, Return, BackSpace, Escape, Delete, Left, Shift_L, F1
        for keysym in [
            0xff09, 0xfe20, 0xff0d, 0xff08, 0xff1b, 0xffff, 0xff51, 0xffe1, 0xffbe,
        ] {
            assert!(!is_character(keysym), "{keysym:#x}");
        }
    }

    const XK_ECARON: u32 = 0x01ec;
    const XK_EURO: u32 = 0x20ac;
    const XK_E: u32 = 0x65;
    const XK_AT: u32 = 0x40;
    const XK_Q: u32 = 0x71;
    const XK_CYRILLIC_YA: u32 = 0x6d1;
    const XK_CONTROL_L: u32 = 0xffe3;
    /// The level-three shift's bit on a layout with AltGr: Mod5.
    const LEVEL3_MASK: u32 = 0x80;
    const CONTROL_MASK: u32 = 4;

    #[test]
    fn a_character_on_the_keymap_is_typed_on_its_key() {
        // A Czech keymap has ě on the key a US one types 2 with.
        let mut keys = keys_on("cz");
        let two = code(&keys, "AE02");
        assert_eq!(wire(keys.key(XK_ECARON, true)), [(two, true, 0)]);
        assert_eq!(wire(keys.key(XK_ECARON, false)), [(two, false, 0)]);
        assert!(keys.upload.is_none());
    }

    #[test]
    fn a_character_at_altgrs_level_is_typed_with_the_level_three_shift() {
        // A Czech keymap types € with AltGr+E; the client sends € bare.
        let mut keys = keys_on("cz");
        let (e, altgr) = (code(&keys, "AD03"), code(&keys, "RALT"));
        assert_eq!(
            wire(keys.key(XK_EURO, true)),
            [(altgr, true, LEVEL3_MASK), (e, true, LEVEL3_MASK)]
        );
        assert_eq!(
            wire(keys.key(XK_EURO, false)),
            [(e, false, LEVEL3_MASK), (altgr, false, 0)]
        );
        // And e after it is e again.
        assert_eq!(wire(keys.key(XK_E, true)), [(e, true, 0)]);
    }

    #[test]
    fn a_character_on_a_held_key_at_another_level_presses_it_again() {
        // A US client's @ and q are both a German keymap's Q, at AltGr and bare.
        let mut keys = keys_on("de");
        let (q, altgr) = (code(&keys, "AD01"), code(&keys, "RALT"));
        assert_eq!(
            wire(keys.key(XK_AT, true)),
            [(altgr, true, LEVEL3_MASK), (q, true, LEVEL3_MASK)]
        );
        // q pressed before @ is let go of is typed, not taken for a repeat.
        assert_eq!(
            wire(keys.key(XK_Q, true)),
            [(q, false, LEVEL3_MASK), (altgr, false, 0), (q, true, 0)]
        );
        // And @'s release leaves the key to q.
        assert_eq!(wire(keys.key(XK_AT, false)), []);
        assert_eq!(wire(keys.key(XK_Q, false)), [(q, false, 0)]);
    }

    #[test]
    fn a_character_only_an_inactive_layout_has_is_bound_to_a_spare_key() {
        // The Russian layout's я is on the key the active US layout types z on.
        let mut keys = keys_on("us,ru");
        let sent = wire(keys.key(XK_CYRILLIC_YA, true));
        let [(spare, true, 0)] = sent[..] else {
            panic!("я is one press on a spare key: {sent:?}");
        };
        assert_ne!(spare, code(&keys, "AB01"));
        let text = keys.upload.take().expect("the keymap with я bound");
        assert_eq!(typed_on(&text, spare), [XK_CYRILLIC_YA]);
        assert_eq!(wire(keys.key(XK_CYRILLIC_YA, false)), [(spare, false, 0)]);
    }

    #[test]
    fn a_new_keymap_does_not_keep_a_latch_no_key_would_take() {
        let keys = keys_on("us,ru");
        let mut modifiers = Modifiers::new(&keys.keymap);
        // Shift and the second layout latched, as latch keys let go of leave them.
        modifiers.state.update_mask(0, SHIFT_MASK, 0, 0, 1, 0);
        let next = modifiers.on(&keys.keymap);
        assert_eq!(next.state.serialize_mods(xkb::STATE_MODS_LATCHED), 0);
        assert_eq!(next.state.serialize_layout(xkb::STATE_LAYOUT_LATCHED), 0);
        assert_eq!(next.state.serialize_layout(xkb::STATE_LAYOUT_EFFECTIVE), 0);
    }

    #[test]
    fn binding_a_spare_keeps_the_layout_a_group_toggle_chose() {
        let mut keys = keys_on("us,ru");
        // The Russian layout locked, as a group toggle leaves it.
        keys.modifiers.state.update_mask(0, 0, 0, 0, 0, 1);
        keys.key(u32::from('a'), true);
        assert!(keys.upload.is_some(), "a, which Russian lacks, is bound");
        assert_eq!(
            keys.modifiers
                .state
                .serialize_layout(xkb::STATE_LAYOUT_LOCKED),
            1
        );
    }

    #[test]
    fn a_level_three_shift_the_client_holds_is_let_go_for_a_plain_character() {
        let mut keys = keys_on("cz");
        let e = code(&keys, "AD03");
        let altgr = keys.keycodes[&XK_ISO_LEVEL3_SHIFT].0;
        assert_eq!(
            wire(keys.key(XK_ISO_LEVEL3_SHIFT, true)),
            [(altgr, true, LEVEL3_MASK)]
        );
        assert_eq!(
            wire(keys.key(XK_E, true)),
            [(altgr, false, 0), (e, true, 0)]
        );
        assert_eq!(
            wire(keys.key(XK_E, false)),
            [(e, false, 0), (altgr, true, LEVEL3_MASK)]
        );
    }

    #[test]
    fn control_held_stays_held_while_a_level_is_reached() {
        let mut keys = keys_on("cz");
        let (e, altgr) = (code(&keys, "AD03"), code(&keys, "RALT"));
        let control = code(&keys, "LCTL");
        assert_eq!(
            wire(keys.key(XK_CONTROL_L, true)),
            [(control, true, CONTROL_MASK)]
        );
        let both = CONTROL_MASK | LEVEL3_MASK;
        assert_eq!(
            wire(keys.key(XK_EURO, true)),
            [(altgr, true, both), (e, true, both)]
        );
    }

    #[test]
    fn a_character_the_keymap_lacks_is_bound_to_a_spare_key() {
        let mut keys = keys_on("us");
        let sent = wire(keys.key(XK_ECARON, true));
        let [(spare, true, 0)] = sent[..] else {
            panic!("one press of a spare key, not {sent:?}");
        };
        assert!(spare <= SPARE_MAX);
        let text = keys.upload.take().expect("a keymap to give the compositor");
        assert_eq!(typed_on(&text, spare), [XK_ECARON]);
        // Typed again, it is the same key, and the keymap is not given again.
        assert_eq!(wire(keys.key(XK_ECARON, false)), [(spare, false, 0)]);
        assert_eq!(wire(keys.key(XK_ECARON, true)), [(spare, true, 0)]);
        assert!(keys.upload.is_none());
    }

    #[test]
    fn a_bound_character_is_typed_whatever_shift_is_held() {
        let mut keys = keys_on("us");
        keys.key(XK_SHIFT_L, true);
        let sent = wire(keys.key(0x01cc, true)); // Ecaron
        let [(spare, true, SHIFT_MASK)] = sent[..] else {
            panic!("the spare key under the client's Shift, not {sent:?}");
        };
        let text = keys.upload.take().expect("a keymap to give the compositor");
        assert_eq!(typed_on(&text, spare), [0x01cc]);
    }

    #[test]
    fn the_least_recently_typed_character_gives_up_its_spare_key() {
        let mut keys = keys_on("us");
        let spares = keys.spares.len();
        assert!(spares > 8, "the us keymap has {spares} spare keys");
        // Characters no US key types, one for every spare.
        let characters: Vec<u32> = (0..spares as u32).map(|at| 0x0100_0100 + at).collect();
        for &sym in &characters {
            keys.key(sym, true);
            keys.key(sym, false);
        }
        // The first is typed again, so the second is now the least recent; a
        // spare is held down by a third, which keeps it.
        keys.key(characters[0], true);
        keys.key(characters[0], false);
        let second = keys.keycodes[&characters[1]].0;
        let third = keys.keycodes[&characters[2]].0;
        keys.key(characters[2], true);
        keys.upload = None;
        let sent = wire(keys.key(0x0100_0400, true));
        assert_eq!(sent, [(second, true, 0)]);
        assert!(!keys.keycodes.contains_key(&characters[1]));
        let text = keys.upload.take().expect("a keymap to give the compositor");
        assert_eq!(typed_on(&text, second), [0x0100_0400]);
        assert_eq!(typed_on(&text, third), [characters[2]]);
        // The held one goes up as the key it went down as.
        assert_eq!(wire(keys.key(characters[2], false)), [(third, false, 0)]);
    }

    #[test]
    fn a_modifier_held_across_a_new_keymap_still_comes_up() {
        let mut keys = keys_on("us");
        keys.key(XK_SHIFT_L, true);
        keys.key(XK_ECARON, true);
        keys.key(XK_ECARON, false);
        assert_eq!(wire(keys.key(XK_SHIFT_L, false)), [(SHIFT, false, 0)]);
        assert_eq!(wire(keys.key(XK_TAB, true)), [(TAB, true, 0)]);
    }

    #[test]
    fn a_character_only_past_an_x11_keycode_is_bound_to_a_spare_key() {
        // A US keymap types € on a key of its own past 255 alone.
        let mut keys = keys_on("us");
        assert!(keys.keycodes[&XK_EURO].0 > SPARE_MAX);
        let sent = wire(keys.key(XK_EURO, true));
        let [(spare, true, 0)] = sent[..] else {
            panic!("one press of a spare key, not {sent:?}");
        };
        assert!(spare <= SPARE_MAX);
        let text = keys.upload.take().expect("a keymap to give the compositor");
        assert_eq!(typed_on(&text, spare), [XK_EURO]);
    }
}
