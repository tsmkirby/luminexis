// SPDX-License-Identifier: GPL-3.0-or-later
// Derived from GreyCard by Jess Olmstead and contributors.
//! Film grain: a noise over the frame as shown, in the frame's own
//! units so a size looks the same at any size of export, laid on the
//! finished picture as luminance, weighted towards the midtones and
//! upper midtones, as a scanned negative shows it. Value noise on a
//! lattice from an integer hash, so the shader and the export draw
//! the same grain to the bit of the hash.

/// The crystal's shape, as film has it: cubic grains are the classic
/// ones, coarse and clumpy; tabular ones are flat, finer and more
/// even for their size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    #[default]
    Cubic,
    Tabular,
}

impl Kind {
    pub const ALL: [Kind; 2] = [Kind::Cubic, Kind::Tabular];

    pub fn name(self) -> &'static str {
        match self {
            Kind::Cubic => "Cubic",
            Kind::Tabular => "Tabular",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.name() == name)
    }

    /// What the crystals are like. The shader's `grain_at` has these
    /// too.
    pub fn character(self) -> Character {
        match self {
            // Large, of every size and strength, lumpy, dyed.
            Kind::Cubic => Character {
                radius: 0.2,
                spread: 0.3,
                floor: 0.0,
                tint: 0.3,
                norm: 1.0,
                order: 1.0,
            },
            // Smaller, alike, even, lightly dyed.
            Kind::Tabular => Character {
                radius: 0.14,
                spread: 0.06,
                floor: 0.6,
                tint: 0.15,
                norm: 2.2,
                order: 0.0,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grain {
    /// The section's switch.
    pub enabled: bool,
    /// How much, 0 to [`AMOUNT_MAX`]: 1 is the full grain the section
    /// has always had, 2 twice it.
    pub amount: f32,
    /// The grain's cell, thousandths of the frame's width.
    pub size: f32,
    /// How even the grain is, 0 to 1 (the panel shows 0 to 100). At
    /// [`ROUGHNESS`], the default, the grain as it has always been; under
    /// it the crystals grow alike in size and strength, an even sheen;
    /// over it they gather in clumps and larger ones join them
    /// ([`Grain::rough`]). Left out of a state at its default, so a state
    /// from before it reads, writes, and is keyed as it was.
    pub roughness: f32,
    pub kind: Kind,
}

/// The Amount's ceiling: twice the full grain of the first builds,
/// whose 0 to 1 it continues on the same law.
pub const AMOUNT_MAX: f32 = 2.0;

/// The default Roughness: the grain as it was before it had one.
pub const ROUGHNESS: f32 = 0.5;

impl Default for Grain {
    fn default() -> Self {
        Self {
            enabled: true,
            amount: 0.0,
            size: 0.5,
            roughness: ROUGHNESS,
            kind: Kind::Cubic,
        }
    }
}

/// edit's `Amount` still means about what it did in the midtones.
pub const GRAIN_SCALE: f32 = 0.12;

/// Where the tonal weighting peaks: a touch above mid grey, where a
/// face or a bright sky sits.
const GRAIN_PEAK: f32 = 0.6;

/// The peak's height, a fraction of `GRAIN_SCALE`: close to what the
/// old shadow-weighted curve gave at mid grey, so an edit's `Amount`
/// reads about the same there even though the curve's shape has
/// moved.
const GRAIN_PEAK_WEIGHT: f32 = 0.8;

/// The floor at the shadow and highlight ends, a fraction of the
/// peak: never under half, so a sky or a bright face still shows
/// grain, and deep shadow keeps some too.
const GRAIN_FLOOR: f32 = 0.55;

/// A hash of a lattice point and a seed to 32 bits. The shader's
/// `grain_hash` is this, so the two must change together.
pub fn hash(x: u32, y: u32, seed: u32) -> u32 {
    let mut h =
        x.wrapping_mul(0x8da6_b343) ^ y.wrapping_mul(0xd816_3841) ^ seed.wrapping_mul(0xcb1a_b31f);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297a_2d39);
    h ^= h >> 15;
    h
}

/// The finest lattice's pitch, thousandths of the frame's width: the
/// smallest size, where every crystal has its home.
pub const BASE: f32 = 0.1;

/// A crystal: its home in the finest lattice (base cell and slot) and
/// what its hash says of it: its place in that cell (0 to 1 each way),
/// its radius (0 to 1), its strength (-1 to 1) and its dye tints (-1
/// to 1), all from one hash's bits.
#[inline]
fn crystal(base: (u32, u32), slot: u32) -> (f32, f32, f32, f32, f32, f32) {
    let h = hash(base.0, base.1, slot + 1);
    let ox = (h & 0x3f) as f32 / 63.0;
    let oy = ((h >> 6) & 0x3f) as f32 / 63.0;
    let r = ((h >> 12) & 0x1f) as f32 / 31.0;
    let amp = ((h >> 17) & 0x7f) as f32 / 127.0 * 2.0 - 1.0;
    let t1 = ((h >> 24) & 0xf) as f32 / 15.0 * 2.0 - 1.0;
    let t2 = ((h >> 28) & 0xf) as f32 / 15.0 * 2.0 - 1.0;
    (ox, oy, r, amp, t1, t2)
}

/// Which of a cell's four candidates stands for it one level up.
#[inline]
fn pick(level: u32, cell: (u32, u32)) -> u32 {
    hash(cell.0, cell.1, 0x100 + level) & 3
}

/// Candidate `d` of the cell at `level`: at the base its slot `d`;
/// above, the pick of child `d`, followed down to its home. The
/// crystal's home cell and slot.
#[inline]
fn candidate(level: u32, cell: (u32, u32), d: u32) -> ((u32, u32), u32) {
    if level == 0 {
        return (cell, d);
    }
    let mut cell = (2 * cell.0 + (d & 1), 2 * cell.1 + (d >> 1));
    let mut level = level - 1;
    while level > 0 {
        let c = pick(level, cell);
        cell = (2 * cell.0 + (c & 1), 2 * cell.1 + (c >> 1));
        level -= 1;
    }
    (cell, pick(0, cell))
}

impl Grain {
    pub fn is_off(&self) -> bool {
        !self.enabled || self.amount <= 0.0
    }

    /// The lattice for the size: its level above the base, and how far
    /// through that level's octave the size is (1 to 2).
    pub fn level(&self) -> (u32, f32) {
        let ratio = self.size.max(BASE) / BASE;
        let level = ratio.log2().floor().max(0.0);
        (level as u32, ratio / 2f32.powf(level))
    }

    /// The grain at (u, v), fractions of a frame `aspect` (width over
    /// height) wide, per channel, about -amount to amount: the
    /// crystals of the cell and its eight neighbors at the size's
    /// level, each a soft bump of its own radius and strength, summed,
    /// tinted a little by their dyes. A crystal keeps its home whatever
    /// the size; the size grows its radius through the octave while
    /// the three of four a coarser cell will not keep fade, so the
    /// coverage holds and nothing moves. The shader's `grain_at` is
    /// this.
    ///
    /// Away from the default Roughness ([`Self::rough`]) the crystals
    /// are drawn more alike and in order, or gather into clusters; at
    /// the default neither runs, and the grain is what it was to the
    /// bit.
    pub fn at(&self, u: f32, v: f32, aspect: f32) -> [f32; 3] {
        // In base cells, kept off zero by more than the coarsest
        // pitch's neighborhood, so the lattice indices stay whole.
        let base_cell = BASE / 1000.0;
        let (x, y) = (u / base_cell + 64.0, v / aspect / base_cell + 64.0);
        self.at_cells(x, y)
    }
    fn at_cells(&self, x: f32, y: f32) -> [f32; 3] {
        let (level, f) = self.level();
        let c = self.kind.character();
        let rough = self.rough();
        let mut sum = field(level, f, x, y, &c, &rough);
        if rough.norm != 1.0 {
            sum = sum.map(|s| s * rough.norm);
        }
        let a = self.amount.clamp(0.0, AMOUNT_MAX) * c.norm;
        sum.map(|s| a * s)
    }

    /// What the Roughness asks of the field, which the shader takes in
    /// two vec4s ([`Rough::shader`]). With `d` the Roughness's way from
    /// its default, -1 to 1:
    ///
    /// - Under the default, the crystals are drawn alike and set in
    ///   order: each one's strength goes `-d` of the way to full and its
    ///   radius `-d` of the way to the middle of its kind's spread; and,
    ///   for cubic grain ([`Character::order`]), each is pulled
    ///   `0.4 (-d)` of the way to the middle of the quarter of its cell
    ///   it stands for, and the three of a cell's four that fade across
    ///   the octave fade `0.3 (-d)` further. At 0 the cubic field is an
    ///   even sheen of crystals alike, near their places in a lattice.
    /// - Over it, the crystals gather: a slow value noise `g`, eight of
    ///   the size's cells to its lattice, read at each crystal's place,
    ///   keeps a crystal with a chance of `1 - d (1 - g) / 4` (every one
    ///   where `g` is 1, half of them at most where it is -1), and makes
    ///   it `1 + 0.4 d g` times as strong. So the grain
    ///   is the same crystals, dense and strong in clusters, sparse and
    ///   faint between them, where they overlap into larger clumps.
    ///
    /// Each is scaled so its energy is the default's: the energy goes as
    /// the strength squared times the radius squared, times one plus
    /// three times the fading candidates' weight squared, times the
    /// kept crystals' mean squared strength, all of which have closed
    /// means. So the Amount means one amount at every Roughness, and
    /// the default's `d` of exactly zero runs none of it.
    pub fn rough(&self) -> Rough {
        let d = (self.roughness.clamp(0.0, 1.0) - ROUGHNESS) * 2.0;
        let mut out = Rough::default();
        if d < 0.0 {
            let c = self.kind.character();
            let even = -d;
            // A strength of `floor + (1 - floor) u`, u even over 0 to 1,
            // moved `even` of the way to 1: `1 - w v`, v even over 0 to 1.
            let strength = |e: f32| {
                let w = (1.0 - e) * (1.0 - c.floor);
                1.0 - w + w * w / 3.0
            };
            // A radius of `radius + spread r`, r moved `even` of the
            // way to a half: `a + b r`.
            let radius = |e: f32| {
                let a = c.radius + 0.5 * c.spread * e;
                let b = c.spread * (1.0 - e);
                a * a + a * b + b * b / 3.0
            };
            // A cell's four candidates, three at the fade's weight.
            let (_, f) = self.level();
            let fade = (4.0 / (f * f) - 1.0) / 3.0;
            out.fade = 1.0 - EVEN_FADE * c.order * even;
            let faded = |s: f32| 1.0 + 3.0 * (fade * s) * (fade * s);
            out.even = even;
            out.pull = EVEN_PULL * c.order * even;
            out.norm = ((strength(0.0) * radius(0.0) * faded(1.0))
                / (strength(even) * radius(even) * faded(out.fade)))
            .sqrt();
        } else if d > 0.0 {
            out.clump = d;
            out.clump_pitch = CLUMP_CELLS * self.size.max(BASE) / BASE;
            // Kept with a chance of `1 - k/2 + k g / 2`, k = 0.5 d, and
            // `1 + a g` as strong, a = 0.4 d: the mean of the product over
            // g, whose mean is 0 and mean square CLUMP_MEAN_SQUARE (its
            // odd moments vanish).
            let (a, k) = (CLUMP_STRENGTH * d, CLUMP_THIN * d);
            let kept = (1.0 - k / 2.0) * (1.0 + a * a * CLUMP_MEAN_SQUARE)
                + k / 2.0 * 2.0 * a * CLUMP_MEAN_SQUARE;
            out.norm = 1.0 / kept.sqrt();
        }
        out
    }
}

/// How far to the middle of its quarter of a cell a crystal is pulled
/// at Roughness 0: part of the way (at 0.7 tabular grain showed a
/// lattice).
const EVEN_PULL: f32 = 0.4;

/// How much further the fading candidates fade at Roughness 0.
const EVEN_FADE: f32 = 0.3;

/// How much stronger a crystal is in the thick of a cluster, and how
/// much fainter between, at full Roughness.
const CLUMP_STRENGTH: f32 = 0.4;

/// How many crystals the thinnest place between clusters loses at full
/// Roughness: half (at all of them the gaps were bald).
const CLUMP_THIN: f32 = 0.5;

/// The clusters' lattice, in cells of the size.
const CLUMP_CELLS: f32 = 8.0;

/// The mean square of the clumps' value noise: its lattice values even
/// over -1 to 1 (a third), times a smoothstep blend's mean of
/// `s² + (1 - s)²`, 26/35, in each direction.
const CLUMP_MEAN_SQUARE: f32 = (26.0 / 35.0) * (26.0 / 35.0) / 3.0;

/// The seed of the clumps' lattice, apart from every other hash's.
const CLUMP_SEED: u32 = 0x200;

/// The seed of a crystal's chance of being kept in a cluster, apart
/// from its own (`crystal`'s, one past its slot) and the picks'.
const KEEP_SEED: u32 = 0x300;

/// The clumps' slow value noise, -1 to 1, at (x, y) in cells of its
/// lattice: a hash at each corner, blended by a smoothstep. The shader's
/// `grain_clump` is this.
#[inline]
fn clump(x: f32, y: f32) -> f32 {
    let (fx, fy) = (x.floor(), y.floor());
    let (i, j) = (fx as u32, fy as u32);
    let (tx, ty) = (x - fx, y - fy);
    let (sx, sy) = (tx * tx * (3.0 - 2.0 * tx), ty * ty * (3.0 - 2.0 * ty));
    let h = |i: u32, j: u32| (hash(i, j, CLUMP_SEED) >> 8) as f32 / 16_777_215.0 * 2.0 - 1.0;
    let top = h(i, j) + (h(i + 1, j) - h(i, j)) * sx;
    let bottom = h(i, j + 1) + (h(i + 1, j + 1) - h(i, j + 1)) * sx;
    top + (bottom - top) * sy
}

/// The crystals of the cell holding (x, y), in base cells, and its
/// eight neighbors at `level`, `f` of the way through its octave, summed
/// per channel ([`Grain::at`]), as the Roughness asks ([`Grain::rough`]):
/// at the default, none of its steps runs. The shader's `grain_field`
/// is this.
fn field(level: u32, f: f32, x: f32, y: f32, c: &Character, rough: &Rough) -> [f32; 3] {
    let pitch = 2f32.powi(level as i32);
    let (ix, iy) = (
        (x / pitch).floor().max(1.0) as u32,
        (y / pitch).floor().max(1.0) as u32,
    );
    // The unpicked candidates' weight: coverage held across the octave.
    let mut fade = (4.0 / (f * f) - 1.0) / 3.0;
    if rough.even > 0.0 {
        fade *= rough.fade;
    }
    let mut sum = [0.0f32; 3];
    for j in 0..3u32 {
        for i in 0..3u32 {
            let cell = (ix + i - 1, iy + j - 1);
            let kept = pick(level, cell);
            for d in 0..4u32 {
                let (home, slot) = candidate(level, cell, d);
                let (mut ox, mut oy, mut r, amp, t1, t2) = crystal(home, slot);
                let mut strength = c.floor + (1.0 - c.floor) * amp.abs();
                if rough.even > 0.0 {
                    r += rough.even * (0.5 - r);
                    strength += rough.even * (1.0 - strength);
                    // Towards the middle of the quarter of the cell it
                    // stands for, in its home cell's own terms.
                    let half = 0.5 * pitch;
                    let mid = (
                        (2 * cell.0 + (d & 1)) as f32 * half + 0.5 * half - home.0 as f32,
                        (2 * cell.1 + (d >> 1)) as f32 * half + 0.5 * half - home.1 as f32,
                    );
                    ox += rough.pull * (mid.0 - ox);
                    oy += rough.pull * (mid.1 - oy);
                }
                let radius = (c.radius + c.spread * r) * f * pitch;
                let (dx, dy) = (home.0 as f32 + ox - x, home.1 as f32 + oy - y);
                let q = (dx * dx + dy * dy) / (radius * radius);
                if q >= 1.0 {
                    continue;
                }
                if rough.clump > 0.0 {
                    // Where it stands in the clusters: kept by chance, and
                    // stronger in the thick of one.
                    let (px, py) = (home.0 as f32 + ox, home.1 as f32 + oy);
                    let g = clump(px / rough.clump_pitch, py / rough.clump_pitch);
                    let chance = 1.0 - CLUMP_THIN * rough.clump * (1.0 - g) * 0.5;
                    let v = (hash(home.0, home.1, KEEP_SEED + slot) >> 8) as f32 / 16_777_216.0;
                    if v >= chance {
                        continue;
                    }
                    strength *= 1.0 + CLUMP_STRENGTH * rough.clump * g;
                }
                let bump = (1.0 - q) * (1.0 - q);
                let strength = amp.signum() * strength;
                let weight = if d == kept { 1.0 } else { fade };
                let g = bump * strength * weight;
                sum[0] += g * (1.0 + c.tint * t1);
                sum[1] += g * (1.0 + c.tint * t2);
                sum[2] += g * (1.0 - c.tint * t1);
            }
        }
    }
    sum
}

/// What the Roughness asks of the field ([`Grain::rough`]): nothing at
/// the default.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rough {
    /// Under the default: how far the crystals are drawn alike, 0 to 1;
    /// how far each is pulled to its quarter's middle; and the factor
    /// on the fading candidates' weight.
    pub even: f32,
    pub pull: f32,
    pub fade: f32,
    /// Over it: how far the crystals gather, 0 to 1, and the clusters'
    /// lattice's pitch in base cells.
    pub clump: f32,
    pub clump_pitch: f32,
    /// The scale that keeps the energy the default's.
    pub norm: f32,
}

impl Default for Rough {
    fn default() -> Self {
        Self {
            even: 0.0,
            pull: 0.0,
            fade: 1.0,
            clump: 0.0,
            clump_pitch: 1.0,
            norm: 1.0,
        }
    }
}

impl Rough {
    /// For the shader's `grain2` and `grain3`: even, the pull, the
    /// fade's factor, the scale; the clumps' depth and pitch.
    pub fn shader(&self) -> [[f32; 4]; 2] {
        [
            [self.even, self.pull, self.fade, self.norm],
            [self.clump, self.clump_pitch, 0.0, 0.0],
        ]
    }
}

impl Grain {
    /// The grain's weight at an encoded luma: peaks at `GRAIN_PEAK`,
    /// in the midtones and upper midtones, and eases off towards both
    /// ends without going under half its peak. The shader's
    /// `grain_apply` has this same curve.
    ///
    /// A scanned negative is why: perceived grain is noise in density,
    /// and density is close to linear in log exposure only through the
    /// film's straight line, so encoded value (which bends that
    /// straight line towards black and white through the toe and
    /// shoulder) carries the most of that noise where the curve's
    /// slope is highest — the midtones and a stop or so over them,
    /// where a face or a clear sky sits — and less at either end: the
    /// toe, close to the film's base with little density left to vary,
    /// and the shoulder, compressing towards white. Grain never
    /// vanishes at either end, the way a print does not.
    fn weight(luma: f32) -> f32 {
        let l = luma.clamp(0.0, 1.0);
        // luma/peak to the 1.5, as `r * r.sqrt()` rather than `powf`:
        // the shader's `sqrt` is precise the way its general `pow` is
        // not, and the two must land on the same bit, pixel for pixel.
        let r = l / GRAIN_PEAK;
        let bump = r * r.sqrt() * ((1.0 - l) / (1.0 - GRAIN_PEAK));
        GRAIN_SCALE * GRAIN_PEAK_WEIGHT * (GRAIN_FLOOR + (1.0 - GRAIN_FLOOR) * bump)
    }

    /// An encoded output value with its grain: `noise` from `at`,
    /// scaled by `weight`'s tonal curve.
    pub fn apply(noise: [f32; 3], e: [f32; 3]) -> [f32; 3] {
        let luma = 0.2126 * e[0] + 0.7152 * e[1] + 0.0722 * e[2];
        let w = Self::weight(luma);
        [
            (e[0] + noise[0] * w).clamp(0.0, 1.0),
            (e[1] + noise[1] * w).clamp(0.0, 1.0),
            (e[2] + noise[2] * w).clamp(0.0, 1.0),
        ]
    }
}

/// What a kind's crystals are like: the smallest radius and the
/// spread above it (in cells of the size's lattice, at most half a
/// cell together, so the neighbors suffice), the least strength (0
/// every strength, 1 all the same), the dye tint, and the scale that
/// brings the sum to about the amount.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Character {
    pub radius: f32,
    pub spread: f32,
    pub floor: f32,
    pub tint: f32,
    pub norm: f32,
    /// How far Roughness under its default sets the crystals in order
    /// ([`Grain::rough`]): fully for cubic grain; not at all for
    /// tabular, whose small even crystals, set in order, stood apart as
    /// dots and lost a tenth of their energy.
    pub order: f32,
}

#[cfg(target_arch = "x86_64")]
mod lanes;

/// A pixel's position is relative to the entire output, never its viewport.
#[derive(Default)]
pub struct Field {
    key: Option<(Plan, usize)>,
    pixels: Vec<[f32; 3]>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plan {
    grain: Grain,
    phase: [f32; 2],
    full: [f32; 2],
    origin: [f32; 2],
}
impl Plan {
    pub fn new(v: crate::Values, seed: u32, full: [u32; 2], origin: [u32; 2]) -> Self {
        let grain = Grain {
            enabled: true,
            amount: v.grain_amount / 100.,
            size: 0.1 * 20f32.powf(v.grain_size / 100.),
            roughness: v.roughness / 100.,
            kind: Kind::Cubic,
        };
        Self {
            grain,
            phase: [(seed & 65535) as f32 / 65536., (seed >> 16) as f32 / 65536.],
            full: full.map(|x| x as f32),
            origin: origin.map(|x| x as f32),
        }
    }
    // Supply identical multipliers to both backends. A reciprocal rounded
    // by the GPU in the pixel loop can put a crystal in the adjacent cell.
    fn grid(&self) -> [f32; 3] {
        let [w, h] = self.full;
        let scale = 1000. / BASE;
        [
            scale / w,
            self.phase[0] * scale + 64.,
            self.phase[1] * (h / w) * scale + 64.,
        ]
    }
    pub fn pack(&self, w: u32, h: u32) -> [[f32; 4]; 7] {
        let c = self.grain.kind.character();
        let (level, f) = self.grain.level();
        let [a, b] = self.grain.rough().shader();
        let [step, x, y] = self.grid();
        [
            [self.grain.amount, level as f32, f, c.radius],
            [c.spread, c.floor, c.tint, c.norm],
            a,
            b,
            [self.full[0], self.full[1], self.origin[0], self.origin[1]],
            [x, y, self.grain.size * self.full[0] / 1000., step],
            [w as f32, h as f32, 0., 0.],
        ]
    }
    pub fn noise(&self, x: usize, y: usize) -> [f32; 3] {
        let [step, u, v] = self.grid();
        let pitch = self.grain.size * self.full[0] / 1000.;
        let sample = |d: f32, e: f32| {
            self.grain.at_cells(
                (self.origin[0] + x as f32 + d) * step + u,
                (self.origin[1] + y as f32 + e) * step + v,
            )
        };
        if pitch >= 2. {
            return sample(0.5, 0.5);
        }
        let mut a = sample(0.25, 0.25);
        for b in [sample(0.75, 0.25), sample(0.25, 0.75), sample(0.75, 0.75)] {
            for k in 0..3 {
                a[k] += b[k];
            }
        }
        a.map(|v| v * 0.25 * pitch.min(1.))
    }
    pub fn apply(&self, data: &mut [f32], width: usize, linear: bool) {
        self.apply_field(data, width, linear, None)
    }
    pub fn preview(&self, data: &mut [f32], width: usize, field: &mut Field) {
        let mut unit = *self;
        unit.grain.amount = 1.;
        if data.len() / 4 > 16_000_000 {
            return self.apply(data, width, true);
        }
        if field.key != Some((unit, width)) || field.pixels.len() != data.len() / 4 {
            field.pixels.resize(data.len() / 4, [0.; 3]);
            lx_par::par_bands_mut(&mut field.pixels, width, 1, |start, band| {
                for (j, row) in band.chunks_mut(width).enumerate() {
                    let y = start + j;
                    #[cfg(target_arch = "x86_64")]
                    let first = if lx_vmath::available() {
                        // SAFETY: runtime feature check, complete groups only.
                        unsafe { lanes::row(&unit, y, row) }
                    } else {
                        0
                    };
                    #[cfg(not(target_arch = "x86_64"))]
                    let first = 0;
                    for (i, p) in row.iter_mut().enumerate().skip(first) {
                        *p = unit.noise(i, y);
                    }
                }
            });
            field.key = Some((unit, width));
        }
        self.apply_field(data, width, true, Some(&field.pixels))
    }
    fn apply_field(
        &self,
        data: &mut [f32],
        width: usize,
        linear: bool,
        field: Option<&[[f32; 3]]>,
    ) {
        lx_par::par_bands_mut(data, 4, 256, |first, band| {
            #[cfg(target_arch = "x86_64")]
            let done = if linear
                && lx_vmath::available()
                && let Some(noise) = field
            {
                // SAFETY: runtime check and a matching noise triple per pixel.
                unsafe { lanes::composite(band, &noise[first..], self.grain.amount) }
            } else {
                0
            };
            #[cfg(not(target_arch = "x86_64"))]
            let done = 0;
            for (i, p) in band.chunks_exact_mut(4).enumerate().skip(done) {
                let n = field.map_or_else(
                    || self.noise((first + i) % width, (first + i) / width),
                    |f| f[first + i].map(|x| x * self.grain.amount),
                );
                let rgb = [p[0], p[1], p[2]];
                let out = if linear {
                    let [r, g, b] = rgb;
                    let e = [
                        1.660491 * r - 0.5876411 * g - 0.0728499 * b,
                        -0.1245505 * r + 1.1328999 * g - 0.0083494 * b,
                        -0.0181508 * r - 0.1005789 * g + 1.1187297 * b,
                    ]
                    .map(|v| {
                        if v <= 0.0031308 {
                            12.92 * v.max(0.)
                        } else {
                            1.055 * v.min(1.).powf(1. / 2.4) - 0.055
                        }
                    });
                    let [r, g, b] = Grain::apply(n, e).map(|v| {
                        if v <= 0.04045 {
                            v / 12.92
                        } else {
                            ((v + 0.055) / 1.055).powf(2.4)
                        }
                    });
                    [
                        0.627404 * r + 0.329283 * g + 0.043313 * b,
                        0.069097 * r + 0.91954 * g + 0.011363 * b,
                        0.016391 * r + 0.088013 * g + 0.895596 * b,
                    ]
                } else {
                    Grain::apply(n, rgb)
                };
                p[..3].copy_from_slice(&out);
            }
        })
    }
}
#[test]
fn anchored() {
    let v = crate::Values {
        grain_amount: 80.,
        grain_size: 55.,
        ..Default::default()
    };
    let a = Plan::new(v, 42, [6051, 4023], [0, 0]);
    let b = Plan::new(v, 42, [6051, 4023], [18, 17]);
    let c = Plan::new(v, 123, [6051, 4023], [0, 0]);
    let mut energy = 0.;
    for i in 0..500 {
        let p = a.noise(i + 18, 32);
        assert_eq!(p, b.noise(i, 15));
        energy += (p[0] - c.noise(i + 18, 32)[0]).abs();
    }
    assert!(energy > 1.);
}

#[test]
fn sampled_strength_and_size() {
    for width in [1919, 4144, 8288] {
        let stats = |size, amount| {
            let plan = Plan::new(
                crate::Values {
                    grain_amount: amount,
                    grain_size: size,
                    ..Default::default()
                },
                42,
                [width, width * 2 / 3],
                [113, 97],
            );
            let mut data = vec![0.5; 256 * 128 * 4];
            let mut cached = data.clone();
            plan.apply(&mut data, 256, true);
            plan.preview(&mut cached, 256, &mut Field::default());
            let mut variance = 0.;
            let mut difference = 0.;
            for (a, b) in data.iter().zip(cached) {
                assert!((a - b).abs() < 1e-5);
            }
            for p in data.windows(5).step_by(4) {
                variance += (p[0] - 0.5).powi(2);
                difference += (p[0] - p[4]).powi(2);
            }
            ((variance / 32768.).sqrt(), difference / variance)
        };
        let fine = stats(35., 60.);
        let coarse = stats(88., 60.);
        let weak = stats(88., 30.);
        eprintln!("{width} fine {fine:?} coarse {coarse:?} weak {weak:?}");
        assert!(fine.0 > 0. && coarse.0 > weak.0 && coarse.1 < fine.1);
    }
}

#[test]
#[cfg(target_arch = "x86_64")]
fn field_bits() {
    if !lx_vmath::available() {
        return;
    }
    for size in [0., 10., 25., 60., 100.] {
        for roughness in [0., 37., 50., 81., 100.] {
            let unit = Plan::new(
                crate::Values {
                    grain_amount: 100.,
                    grain_size: size,
                    roughness,
                    ..Default::default()
                },
                1234567,
                [2880, 1620],
                [137, 9],
            );
            for y in [0, 1, 127, 300] {
                let mut row = [[0.; 3]; 256];
                unsafe {
                    lanes::row(&unit, y, &mut row);
                }
                for (x, p) in row.iter().enumerate() {
                    assert_eq!(
                        p.map(f32::to_bits),
                        unit.noise(x, y).map(f32::to_bits),
                        "{size} {roughness} {x} {y}"
                    );
                }
            }
        }
    }
}

#[test]
#[ignore = "full preview field timing"]
fn field_cost() {
    let mut cache = Field::default();
    let mut data = vec![0.5; 2880 * 1620 * 4];
    for size in [25., 10., 60.] {
        let plan = Plan::new(
            crate::Values {
                grain_amount: 50.,
                grain_size: size,
                ..Default::default()
            },
            1234567,
            [2880, 1620],
            [0, 0],
        );
        for _ in 0..2 {
            let start = std::time::Instant::now();
            plan.preview(&mut data, 2880, &mut cache);
            eprintln!("size {size} field and composite {:?}", start.elapsed());
        }
    }
}
