//! TelepadTarget (base/item/coordselector/TelepadTarget) and the travel system's pure numbers: what the location
//! printouts, the telepad, the dialing device's list and the Rod of Return keep, the telepad's power, the dialer's
//! search box, the telepad's 3x3 parts, and the target selection's angle and marker scale (TravelController).
//!
//! 1.12 numbered dimensions; 26.3 names them, so a target's dimension is the level's id (`minecraft:overworld`)
//! where Java kept an int. The NBT keeps Java's keys (NbtValue REMOTE_POS "pos", REMOTE_D "d", REMOTE_NAME "name").

use crate::util::*;
use mod_api::*;


#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Target {
    pub pos: Pos,
    /// The level's id; empty is Java's Integer.MIN_VALUE (no target).
    pub dim: String,
    pub name: String,
}

impl Target {
    pub(crate) fn new(pos: Pos, dim: &str) -> Target {
        Target { pos, dim: dim.to_owned(), name: String::new() }
    }

    /// isValid: a location and a dimension.
    pub(crate) fn valid(&self) -> bool {
        !self.dim.is_empty()
    }

    pub(crate) fn write(&self, c: &mut Compound) {
        sia(c, "pos", self.pos.to_vec());
        ss(c, "d", &self.dim);
        ss(c, "name", &self.name);
    }

    pub(crate) fn to_nbt(&self) -> Compound {
        let mut c = Compound::new();
        self.write(&mut c);
        c
    }

    /// readFromNBT: none without a position.
    pub(crate) fn read(c: &Compound) -> Option<Target> {
        let p = gia(c, "pos");
        if p.len() != 3 {
            return None;
        }
        Some(Target { pos: [p[0], p[1], p[2]], dim: gs(c, "d").unwrap_or_default(), name: gs(c, "name").unwrap_or_default() })
    }

    pub(crate) fn of_stack(s: &ItemStack) -> Option<Target> {
        Target::read(&custom_data(s)?)
    }

    /// writeToNBT(stack): the target in the stack's data, and its name as the stack's name (setStackDisplayName;
    /// none for an unnamed one).
    pub(crate) fn to_stack(&self, s: &mut ItemStack) {
        let mut d = custom_data(s).unwrap_or_default();
        self.write(&mut d);
        set_custom_data(s, d);
        let name = (!self.name.is_empty()).then(|| Tag::String(js(&format!("\"{}\"", json_escape(&self.name)))));
        set_component(s, "minecraft:custom_name", name);
    }

    /// getChatString: "name x y z dimension".
    pub(crate) fn chat(&self) -> String {
        let mut s = String::new();
        if !self.name.is_empty() {
            s.push_str(&self.name);
            s.push(' ');
        }
        s.push_str(&format!("{} {} {} {}", self.pos[0], self.pos[1], self.pos[2], dim_name(&self.dim)));
        s
    }
}

fn json_escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

/// getDimenionName: the dimension type's name (`overworld`, `the_nether`, `the_end`); a modded one by its id.
pub(crate) fn dim_name(dim: &str) -> String {
    dim.strip_prefix("minecraft:").unwrap_or(dim).to_owned()
}

/// The label's 32 characters (TextFieldEnder.setMaxStringLength(32)), without control characters.
pub(crate) fn clean_label(s: &str) -> String {
    s.chars().filter(|c| !c.is_control() && *c != '\u{a7}').take(32).collect()
}

// ---- The telepad's power (TileTelePad.calculateTeleportPower)

/// requiredPower: `telepadPowerCoefficient * ln(0.005 * distance + 1)` in one dimension (the distance between the
/// block positions, rounded up), `telepadPowerInterdimensional` between dimensions. Java clamps only the value it
/// returns, which nobody reads: the kept requirement is unclamped.
pub(crate) fn telepad_power(from: Pos, to: Pos, same_dim: bool) -> i32 {
    if !same_dim {
        return super::telepad_power_interdim();
    }
    let d = (0..3).map(|i| f64::from(from[i] - to[i]).powi(2)).sum::<f64>().sqrt().ceil();
    ((0.005 * d + 1.0).ln() * f64::from(super::telepad_power_coeff())) as i32
}

// ---- The telepad's 3x3 (render/BlockType): each part's offset from the master, as its block state names it

pub(crate) const PARTS: [(&str, [i32; 3]); 9] = [
    ("master", [0, 0, 0]),
    ("n", [0, 0, -1]),
    ("ne", [1, 0, -1]),
    ("e", [1, 0, 0]),
    ("se", [1, 0, 1]),
    ("s", [0, 0, 1]),
    ("sw", [-1, 0, 1]),
    ("w", [-1, 0, 0]),
    ("nw", [-1, 0, -1]),
];

/// getLocationOfMaster: where a part's master is; None for a single block (or an unknown part).
pub(crate) fn master_of(pos: Pos, part: &str) -> Option<Pos> {
    let (_, o) = PARTS.iter().find(|(n, _)| *n == part)?;
    Some([pos[0] - o[0], pos[1] - o[1], pos[2] - o[2]])
}

/// The part a block at `pos` plays in the 3x3 around `master`.
pub(crate) fn part_at(master: Pos, pos: Pos) -> Option<&'static str> {
    let o = [pos[0] - master[0], pos[1] - master[1], pos[2] - master[2]];
    PARTS.iter().find(|(_, d)| *d == o).map(|(n, _)| *n)
}

/// BlockTelePad.getStateForPlacement: the master of the 3x3 a block placed at `pos` completes, given whether a block
/// is a single (unformed) telepad. findSouthWestCorner walks south then west over singles (two at most each);
/// getMasterPosForNewMB wants nine singles north-east of that corner.
pub(crate) fn new_master(pos: Pos, single: impl Fn(Pos) -> bool) -> Option<Pos> {
    let mut c = pos;
    for _ in 0..2 {
        let s = [c[0], c[1], c[2] + 1];
        if !single(s) {
            break;
        }
        c = s;
    }
    for _ in 0..2 {
        let w = [c[0] - 1, c[1], c[2]];
        if !single(w) {
            break;
        }
        c = w;
    }
    for i in 0..3 {
        for j in 0..3 {
            let t = [c[0] + j, c[1], c[2] - i];
            if t != pos && !single(t) {
                return None;
            }
        }
    }
    Some([c[0] + 1, c[1], c[2] - 1])
}

// ---- The dialing device (TileDialingDevice.getBounds, DialerFacing)

const DIRS: [(&str, [i32; 3]); 6] =
    [("down", [0, -1, 0]), ("up", [0, 1, 0]), ("north", [0, 0, -1]), ("south", [0, 0, 1]), ("west", [-1, 0, 0]), ("east", [1, 0, 0])];

pub(crate) fn dir(name: &str) -> [i32; 3] {
    DIRS.iter().find(|(n, _)| *n == name).map_or([0, 0, -1], |(_, d)| *d)
}

/// EnumFacing.rotateY: north, east, south, west.
fn rotate_y(d: [i32; 3]) -> [i32; 3] {
    [-d[2], d[1], d[0]]
}

fn off(p: Pos, d: [i32; 3], n: i32) -> Pos {
    [p[0] + d[0] * n, p[1] + d[1] * n, p[2] + d[2] * n]
}

/// The 8x8x8 box in front of the dialer's input side (`facing`, DialerFacing.getInputSide) it finds its telepad in:
/// one to eight blocks forward, four to each side less one, as getBounds lays it out. (min, max) inclusive.
pub(crate) fn dialer_bounds(pos: Pos, facing: &str) -> (Pos, Pos) {
    let forward = dir(facing);
    let (up, side) = if forward[1] == 0 { ([0, 1, 0], rotate_y(forward)) } else { ([0, 0, -1], [1, 0, 0]) };
    let a = off(off(off(pos, forward, 1), side, -4), up, -4);
    let b = off(off(off(pos, forward, 8), side, 3), up, 3);
    ([a[0].min(b[0]), a[1].min(b[1]), a[2].min(b[2])], [a[0].max(b[0]), a[1].max(b[1]), a[2].max(b[2])])
}

/// BlockItemDialingDevice.placeBlockAt: the face the dialer sits on (DialerFacing.getSide: the clicked face's
/// opposite) and its input side from the hit point on that face, or the player's heading on a floor or ceiling.
pub(crate) fn dialer_placement(clicked_face: [i32; 3], hit: [f64; 3], looking: &'static str) -> (&'static str, &'static str) {
    let side = DIRS.iter().find(|(_, d)| *d == [-clicked_face[0], -clicked_face[1], -clicked_face[2]]).map_or("down", |(n, _)| *n);
    let (hx, hy, hz) = (hit[0], hit[1], hit[2]);
    let (dx, dy, dz) = ((0.5 - hx).abs(), (0.5 - hy).abs(), (0.5 - hz).abs());
    let input = match side {
        "down" | "up" => looking,
        "north" | "south" => {
            if dx < dy {
                if hy > 0.5 { "up" } else { "down" }
            } else if hx > 0.5 {
                "east"
            } else {
                "west"
            }
        }
        _ => {
            if dy < dz {
                if hz > 0.5 { "south" } else { "north" }
            } else if hy > 0.5 {
                "up"
            } else {
                "down"
            }
        }
    };
    (side, input)
}

// ---- Target selection (TravelController)

pub(crate) const HIT_ANGLE: f64 = 0.087;
pub(crate) const MISS_ANGLE: f64 = std::f64::consts::PI / 5.0;

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn len(a: [f64; 3]) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

/// getCandidateDistanceAndAngle: the distance from the eye to `loc` and the angle between the look and it.
pub(crate) fn distance_and_angle(eye: [f64; 3], look: [f64; 3], loc: [f64; 3]) -> (f64, f64) {
    let r = sub(loc, eye);
    let d = len(r);
    if d <= 0.0 {
        return (0.0, 0.0);
    }
    let dot = (look[0] * r[0] + look[1] * r[1] + look[2] * r[2]) / d;
    (d, dot.clamp(-1.0, 1.0).acos())
}

/// getScaleForCandidate: how big a target's marker is drawn: a tenth of the screen's width at the distance when the
/// look is on it (fullScreenScaling), 1.5 blocks when it is off by π/5 or more, between in between; times
/// 5 * visualScale.
pub(crate) fn marker_scale(distance: f64, angle: f64, fov_degrees: f64) -> f64 {
    let full = (fov_degrees.to_radians() / 2.0).tan() * 2.0 * distance;
    let hit = 0.1 * full;
    let miss = 1.5;
    let base = 5.0 * f64::from(super::visual_scale());
    if angle < HIT_ANGLE {
        base * hit
    } else if angle < MISS_ANGLE {
        let lerp = (angle - HIT_ANGLE) / (MISS_ANGLE - HIT_ANGLE);
        base * (hit + lerp * (miss - hit))
    } else {
        base * miss
    }
}

/// getRequiredPower: the staff's energy for a travel of `distance` blocks (eye to the target's centre).
pub(crate) fn staff_cost(distance: f64, per_block: f32) -> i32 {
    (distance * f64::from(per_block)) as i32
}

/// The look vector from yaw and pitch in degrees (Entity.getVectorForRotation).
pub(crate) fn look_vector(yaw: f32, pitch: f32) -> [f64; 3] {
    let (y, p) = (f64::from(yaw).to_radians(), f64::from(pitch).to_radians());
    [-y.sin() * p.cos(), -p.sin(), y.cos() * p.cos()]
}

// ---- The Rod of Return (ItemRodOfReturn.updateStackNBT / useEnergy)

/// The energy a use of `ticks_left` remaining takes: (ticksToActivate - timeLeft) * energyPerTick; None when it was
/// let go too early to count (timeLeft > ticksToActivate - 10).
pub(crate) fn rod_energy(ticks_left: i32) -> Option<i64> {
    let t = super::rod_ticks();
    if ticks_left > t - 10 {
        return None;
    }
    Some(i64::from(t - ticks_left) * i64::from(super::rod_rf_per_tick()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn telepad_power_follows_the_log_curve() {
        // 1000 blocks: 100000 * ln(6) = 179175.
        assert_eq!(telepad_power([0, 64, 0], [1000, 64, 0], true), 179_175);
        // A short hop stays under Java's 5000 floor (the floor is never kept).
        assert_eq!(telepad_power([0, 64, 0], [3, 64, 4], true), 2_469);
        assert_eq!(telepad_power([0, 64, 0], [3, 64, 4], false), 100_000);
    }

    #[test]
    fn telepad_parts_point_back_at_their_master() {
        let m = [10, 64, -5];
        for (name, o) in PARTS {
            let p = [m[0] + o[0], m[1] + o[1], m[2] + o[2]];
            assert_eq!(master_of(p, name), Some(m));
            assert_eq!(part_at(m, p), Some(name));
        }
        assert_eq!(master_of(m, "single"), None);
    }

    #[test]
    fn a_ninth_single_forms_the_3x3() {
        let singles: Vec<Pos> = (0..3).flat_map(|x| (0..3).map(move |z| [x, 0, z])).collect();
        let single = |p: Pos| singles.contains(&p);
        for p in &singles {
            assert_eq!(new_master(*p, single), Some([1, 0, 1]), "from {p:?}");
        }
        // Eight in an L: nothing forms.
        let eight: Vec<Pos> = singles.iter().copied().filter(|p| *p != [2, 0, 0]).collect();
        assert_eq!(new_master([0, 0, 0], |p| eight.contains(&p) || p == [0, 0, 0]), None);
    }

    #[test]
    fn dialer_box_is_eight_blocks_in_front() {
        let (a, b) = dialer_bounds([0, 0, 0], "north");
        assert_eq!((a, b), ([-4, -4, -8], [3, 3, -1]));
        let (a, b) = dialer_bounds([0, 0, 0], "up");
        assert_eq!((a, b), ([-4, 1, -3], [3, 8, 4]));
    }

    #[test]
    fn dialer_placement_reads_the_hit() {
        // On a north face of the block behind (clicked face south): the dialer's side is north.
        assert_eq!(dialer_placement([0, 0, 1], [0.5, 0.9, 1.0], "north"), ("north", "up"));
        assert_eq!(dialer_placement([0, 1, 0], [0.5, 1.0, 0.5], "east"), ("down", "east"));
    }

    #[test]
    fn selection_angle_and_scale() {
        let (d, a) = distance_and_angle([0.0; 3], [0.0, 0.0, 1.0], [0.0, 0.0, 10.0]);
        assert!((d - 10.0).abs() < 1e-9 && a.abs() < 1e-9);
        let (_, a) = distance_and_angle([0.0; 3], [0.0, 0.0, 1.0], [10.0, 0.0, 0.0]);
        assert!((a - std::f64::consts::FRAC_PI_2).abs() < 1e-9);
        // Off the look by more than π/5: 1.5 blocks.
        assert!((marker_scale(10.0, 1.0, 70.0) - 1.5).abs() < 1e-6);
        // On it: a tenth of the view's width there.
        let s = marker_scale(10.0, 0.0, 90.0);
        assert!((s - 2.0).abs() < 1e-6);
    }

    #[test]
    fn rod_energy_counts_the_ticks_used() {
        assert_eq!(rod_energy(41), None);
        assert_eq!(rod_energy(40), Some(10 * 35_000));
        assert_eq!(rod_energy(0), Some(50 * 35_000));
    }

    #[test]
    fn staff_cost_is_per_block() {
        assert_eq!(staff_cost(10.4, 250.0), 2600);
    }

    #[test]
    fn labels_are_cut() {
        assert_eq!(clean_label(&"x".repeat(40)).len(), 32);
        assert_eq!(clean_label("a\nb"), "ab");
    }
}
