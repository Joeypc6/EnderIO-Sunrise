//! Ender IO's key bindings (`KeyTracker`) and the field-of-view zoom (`FovZoomHandler`).
//!
//! The keys are Sunrise key mappings (`Registrar::register_key_mapping`): listed under Ender IO on Options > Controls,
//! rebindable, the player's choice kept by the game. Their labels are Java's `enderio.keybind.<name>` lang keys and
//! their categories Java's (`key.category.tools`, `key.category.camera`). A press is read on the client's tick
//! (`consume_click`, with no screen open) and does what Java's action did; anything that changes the world is a
//! payload the server checks, as everywhere in this port (the Yeta wrench's mode change is `conduits::bundle`'s).
//!
//! Java's other keys belong to systems other groups port. Each adds its row to [`KEYS`] with its action:
//! - Dark Steel (the armour group): `inventory` (I), `dsu`, `glidertoggle` (G), `soundlocator`, `nightvision` (P),
//!   `gogglesofrevealing`, `stepassist`, `speed`, `jump`, `top`, `tnt`, all in `key.category.darksteelarmor`;
//! - `magnet` (`key.category.tools`, the world group's electromagnet).
//! A row without an action would be a key that does nothing, so none is registered for them yet.

use mod_api::*;
use std::sync::Mutex;

/// One key: its name (Java's enum constant, lower case), default, category and what pressing it does.
pub(crate) struct Key {
    pub(crate) name: &'static str,
    /// The default key (`key.keyboard.y`; `key.keyboard.unknown` for none, as Java's code 0).
    pub(crate) default: &'static str,
    pub(crate) category: &'static str,
    /// The press, on the client. `None` for the keys that are read while held (the zoom's plus and minus).
    pub(crate) action: Option<fn(&mut dyn ClientHost)>,
}

const TOOLS: &str = "key.category.tools";
const CAMERA: &str = "key.category.camera";

pub(crate) static KEYS: &[Key] = &[
    // TODO(armour group): the Dark Steel keys, here.
    Key { name: "yetawrenchmode", default: "key.keyboard.y", category: TOOLS, action: Some(yeta_wrench_mode) },
    // TODO(world group): `magnet`, here.
    Key { name: "fovreset", default: "key.keyboard.unknown", category: CAMERA, action: Some(fov_reset) },
    Key { name: "fovunreset", default: "key.keyboard.unknown", category: CAMERA, action: Some(fov_unreset) },
    Key { name: "fovstore", default: "key.keyboard.unknown", category: CAMERA, action: Some(fov_store) },
    Key { name: "fovrecall", default: "key.keyboard.unknown", category: CAMERA, action: Some(fov_recall) },
    Key { name: "fovplus", default: "key.keyboard.unknown", category: CAMERA, action: None },
    Key { name: "fovminus", default: "key.keyboard.unknown", category: CAMERA, action: None },
    Key { name: "fovplusfast", default: "key.keyboard.unknown", category: CAMERA, action: None },
    Key { name: "fovminusfast", default: "key.keyboard.unknown", category: CAMERA, action: None },
];

/// `Registrar` side: the mappings.
pub(crate) fn register(r: &mut dyn Registrar) {
    for k in KEYS {
        r.register_key_mapping(
            KeyRegistration::new(k.name, k.default)
                .label(&format!("enderio.keybind.{}", k.name))
                .category(k.category)
                .context(KeyConflictContext::InGame),
        );
    }
}

fn held(host: &dyn ClientHost, name: &str) -> bool {
    host.mod_key_mapping("enderio", name).is_ok_and(|m| m.is_down(host).unwrap_or(false))
}

/// The client's tick: each pressed key's action, then the zoom's held keys.
pub(crate) fn client_tick(host: &mut dyn ClientHost) {
    for k in KEYS {
        let Some(action) = k.action else { continue };
        if host.mod_key_mapping("enderio", k.name).is_ok_and(|m| m.consume_click(host).unwrap_or(false)) {
            action(host);
        }
    }
    let plus_fast = held(&*host, "fovplusfast");
    let minus_fast = held(&*host, "fovminusfast");
    let plus = held(&*host, "fovplus");
    let minus = held(&*host, "fovminus");
    zoom(|z| z.tick(plus_fast, minus_fast, plus, minus));
}

// ---- The Yeta wrench's mode (KeyTracker.YetaWrenchAction)

/// The wrench in hand: the next display mode, the previous one while sneaking; the conduit probe: its other mode.
fn yeta_wrench_mode(host: &mut dyn ClientHost) {
    let sneak = host.is_key_down("key.keyboard.left.shift") || host.is_key_down("key.keyboard.right.shift");
    crate::conduits::hooks::tool_mode(host, !sneak);
}

// ---- The zoom (FovZoomHandler)

/// The zoom's levels: each tick the next one follows the held keys, the picture eases between the last and the next.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Zoom {
    pub(crate) last: f64,
    pub(crate) next: f64,
    pre_reset: f64,
    saved: f64,
}

impl Default for Zoom {
    fn default() -> Self {
        Self { last: 1.0, next: 1.0, pre_reset: 1.0, saved: 1.0 }
    }
}

impl Zoom {
    /// One game tick: the held keys (fast ones first, as Java's chain) change the level by 5% or 1%, within 0.05..1.3.
    pub(crate) fn tick(&mut self, plus_fast: bool, minus_fast: bool, plus: bool, minus: bool) {
        self.last = self.next;
        if plus_fast {
            self.next *= 1.05;
        } else if minus_fast {
            self.next /= 1.05;
        } else if plus {
            self.next *= 1.01;
        } else if minus {
            self.next /= 1.01;
        }
        self.next = self.next.clamp(0.05, 1.3);
    }

    /// The multiplier for the field of view at `partial` of the tick.
    pub(crate) fn at(&self, partial: f64) -> f64 {
        self.next * partial + self.last * (1.0 - partial)
    }

    fn reset(&mut self) {
        self.pre_reset = self.next;
        self.last = 1.0;
        self.next = 1.0;
    }

    fn unreset(&mut self) {
        self.next = self.pre_reset;
    }

    fn store(&mut self) {
        self.saved = self.next;
    }

    fn recall(&mut self) {
        self.next = self.saved;
    }
}

static ZOOM: Mutex<Zoom> = Mutex::new(Zoom { last: 1.0, next: 1.0, pre_reset: 1.0, saved: 1.0 });

fn zoom<T>(f: impl FnOnce(&mut Zoom) -> T) -> T {
    f(&mut ZOOM.lock().unwrap_or_else(|e| e.into_inner()))
}

fn fov_reset(_host: &mut dyn ClientHost) {
    zoom(Zoom::reset);
}

fn fov_unreset(_host: &mut dyn ClientHost) {
    zoom(Zoom::unreset);
}

fn fov_recall(_host: &mut dyn ClientHost) {
    zoom(Zoom::recall);
}

/// FovStoreAction: the level kept, and said on the action bar (`enderio.keybind.zoom.stored`).
fn fov_store(host: &mut dyn ClientHost) {
    zoom(Zoom::store);
    let _ = host.set_overlay_message(Text::translate("enderio.keybind.zoom.stored", Vec::new()), false);
}

/// FovZoomHandler.onFov: the degrees times the eased level.
pub(crate) fn compute_fov(event: &mut ComputeFovEvent) {
    let level = zoom(|z| z.at(f64::from(event.partial)));
    if (level - 1.0).abs() > f64::EPSILON {
        event.degrees = (f64::from(event.degrees) * level) as f32;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_follows_held_keys_within_limits() {
        let mut z = Zoom::default();
        z.tick(false, false, true, false);
        assert!((z.next - 1.01).abs() < 1e-12 && (z.last - 1.0).abs() < 1e-12);
        for _ in 0..100 {
            z.tick(true, false, false, false);
        }
        assert!((z.next - 1.3).abs() < 1e-12, "capped at 1.3");
        for _ in 0..500 {
            z.tick(false, true, false, false);
        }
        assert!((z.next - 0.05).abs() < 1e-12, "capped at 0.05");
    }

    #[test]
    fn fast_keys_win_over_slow_ones() {
        let mut z = Zoom::default();
        z.tick(true, false, false, true);
        assert!((z.next - 1.05).abs() < 1e-12);
    }

    #[test]
    fn reset_unreset_store_recall() {
        let mut z = Zoom::default();
        z.tick(false, true, false, false);
        let zoomed = z.next;
        z.store();
        z.reset();
        assert_eq!((z.last, z.next), (1.0, 1.0));
        z.unreset();
        assert_eq!(z.next, zoomed);
        z.reset();
        z.recall();
        assert_eq!(z.next, zoomed);
    }

    #[test]
    fn partial_ticks_ease() {
        let z = Zoom { last: 1.0, next: 0.5, pre_reset: 1.0, saved: 1.0 };
        assert!((z.at(0.0) - 1.0).abs() < 1e-12 && (z.at(1.0) - 0.5).abs() < 1e-12 && (z.at(0.5) - 0.75).abs() < 1e-12);
    }
}
