//! The dot's motion, computed from a measured logo and a few parameters.
//!
//! Two variants: `Roll` (the dot drops into the slit, rolls through the ring as drawn and
//! leaves) and `Spin` (the ring is redrawn as a circle; the dot runs laps inside it, speeding
//! up, then leaves). Distances and gravity scale with the logo's height, so a logo drawn at
//! any size moves the same way. Every value is a plain function of time: same input, same
//! frames.

use crate::analyze::Logo;
use crate::svg::Pt;
use anyhow::{bail, Result};
use std::f64::consts::TAU;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variant {
    Roll,
    Spin,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorMode {
    /// The dot keeps its colour.
    None,
    /// The dot's colour blends into the ring's while it spins.
    Blend,
    /// The ring's colour floods the dot from the side pressed against the wall.
    Fill,
}

#[derive(Clone, Debug)]
pub struct Params {
    pub variant: Variant,
    pub color: ColorMode,
    pub loops: u32,
    /// Top speed inside the ring, turns per second.
    pub spin_rps: f64,
    /// Speed on the wall at first, times the speed the dot came in with.
    pub start_speed: f64,
    /// How long the laps stay slow before speeding up (1 = steady acceleration).
    pub ease: f64,
    /// How far the dot swoops in from the wall when it joins and leaves it, times its run radius.
    pub dip: f64,
    /// When the colour starts and ends changing, as fractions of the laps.
    pub mix_start: f64,
    pub mix_end: f64,
    /// Frame width over height.
    pub aspect: f64,
    /// The spin's ring, redrawn as a circle: its radii, when not the ones measured.
    pub ring_outer: Option<f64>,
    pub ring_inner: Option<f64>,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            variant: Variant::Roll,
            color: ColorMode::None,
            loops: 6,
            spin_rps: 5.0,
            start_speed: 0.55,
            ease: 2.5,
            dip: 0.45,
            mix_start: 0.15,
            mix_end: 0.85,
            aspect: 16.0 / 9.0,
            ring_outer: None,
            ring_inner: None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct DotState {
    pub x: f64,
    pub y: f64,
    /// Turn of the dot on itself, degrees.
    pub rot: f64,
    pub sx: f64,
    pub sy: f64,
    pub visible: bool,
    /// 0 = the dot's own colour, 1 = the ring's.
    pub mix: f64,
    /// Direction from the ring's centre to the dot, degrees: where the colour floods from.
    pub edge: f64,
}

/// The api0 logo's height in its own units: gravity and margins were tuned on it.
const REF_HEIGHT: f64 = 1920.6;
const HOLD_START: f64 = 0.8;
const CROUCH: f64 = 0.18;
const GAP: f64 = 0.35;
const SETTLE: f64 = 0.45;
const HOLD_END: f64 = 1.0;
const IMPACT: f64 = 0.14;

#[derive(Clone, Debug)]
struct Fall {
    t: f64,
    vx: f64,
    vy: f64,
    /// Speed along the slit right after the fall.
    v_after: f64,
    impact: bool,
}

#[derive(Clone, Debug)]
pub struct Plan {
    pub variant: Variant,
    pub color: ColorMode,
    pub frame: [f64; 4],
    pub total: f64,
    pub notes: Vec<String>,
    // shared
    g: f64,
    r: f64,
    dot_c: Pt,
    c: Pt,
    d: Pt,
    roll_a: f64,
    s1: f64,
    fall: Fall,
    top: f64,
    // roll and exit along the slit
    s_exit: f64,
    v_exit: f64,
    p_exit: Pt,
    t_off: f64,
    // spin
    pub ring_c: Pt,
    pub ro: f64,
    pub ri: f64,
    rp: f64,
    sgn: f64,
    s_e: f64,
    v_e: f64,
    w1: f64,
    w2: f64,
    t_b: f64,
    t_c: f64,
    t_d: f64,
    th_in: f64,
    th_b_end: f64,
    th_x: f64,
    ease: f64,
    s_x: f64,
    v_x: f64,
    mix: (f64, f64),
    /// Phase boundaries, seconds.
    pub marks: Vec<f64>,
}

fn solve_fall(p0: Pt, p1: Pt, d: Pt, g: f64, unit: f64) -> Fall {
    let (dx, dy) = (p1.x - p0.x, p1.y - p0.y);
    // Arriving along the slit: the end velocity parallel to it.
    if d.x.abs() > 1e-9 {
        let t2 = 2.0 * (dx * d.y - dy * d.x) / (g * d.x);
        if t2 > 0.0 && dx * d.x > 0.0 {
            let t = t2.sqrt();
            let (vx, vy) = (dx / t, dy / t - g * t / 2.0);
            let v_after = vx.hypot(vy + g * t);
            return Fall { t, vx, vy, v_after, impact: false };
        }
    }
    // No such path (the dot sits above the slit's line): a small hop, then it lands on the slit.
    let h = (0.06 * unit).max(-dy + 0.04 * unit);
    let vy = -(2.0 * g * h).sqrt();
    let t = (-vy + (vy * vy + 2.0 * g * dy).max(0.0).sqrt()) / g;
    let vx = dx / t;
    let v_land = (vx * d.x + (vy + g * t) * d.y).max(0.0);
    Fall { t, vx, vy, v_after: 0.85 * v_land, impact: true }
}

/// Time for a body at `p` moving at `v` under gravity to leave the frame by any side.
fn time_off_frame(p: Pt, v: Pt, g: f64, frame: [f64; 4], margin: f64) -> f64 {
    let (left, right, bottom) = (frame[0] - margin, frame[0] + frame[2] + margin, frame[1] + frame[3] + margin);
    let mut t = (-v.y + (v.y * v.y + 2.0 * g * (bottom - p.y)).max(0.0).sqrt()) / g;
    if v.x > 1e-9 {
        t = t.min((right - p.x) / v.x);
    } else if v.x < -1e-9 {
        t = t.min((left - p.x) / v.x);
    }
    t.max(0.0)
}

impl Plan {
    pub fn new(logo: &Logo, p: &Params) -> Result<Self> {
        let unit = logo.height();
        let k = unit / REF_HEIGHT;
        let g = 4500.0 * k;
        let margin = 60.0 * k;
        let r = logo.dot_r;
        let d = logo.dir;
        let c = if p.variant == Variant::Roll { logo.slit_c } else { logo.ring_c };
        let on_line = |s: f64| Pt::new(c.x + s * d.x, c.y + s * d.y);
        let roll_a = g * d.y * 5.0 / 7.0;
        let mut notes = Vec::new();
        let ro = p.ring_outer.unwrap_or(logo.ro);
        let ri = p.ring_inner.unwrap_or(logo.ri);
        if ri >= ro || ri <= 0.0 {
            bail!("the ring's inner radius ({ri:.0}) must be above 0 and under its outer radius ({ro:.0})");
        }

        // Frame: the logo with a margin, at the asked aspect.
        let (w, h) = (logo.width(), logo.height());
        let fw = (w * 1.2).max(h * 1.6 * p.aspect);
        let fh = fw / p.aspect;
        let (cx, cy) = ((logo.bbox[0] + logo.bbox[2]) / 2.0, (logo.bbox[1] + logo.bbox[3]) / 2.0);
        let frame = [cx - fw / 2.0, cy - fh / 2.0, fw, fh];
        let top = frame[1] - 1.5 * r;
        let t_drop = (2.0 * (logo.dot_c.y - top) / g).sqrt();

        // Where the slit's mouths are along its axis (s = 0 at the ring's centre).
        let (s_in, s_out) = match p.variant {
            Variant::Spin => (-ro, ro),
            Variant::Roll => {
                let n = Pt::new(-d.y, d.x);
                let off = r + 0.01 * unit;
                let step = unit / 600.0;
                let (mut lo, mut hi) = (f64::MAX, f64::MIN);
                let mut s = -2.0 * logo.ro;
                while s < 2.0 * logo.ro {
                    let q = on_line(s);
                    let covered = [-off, 0.0, off]
                        .iter()
                        .any(|o| logo.geo.inside(&logo.ring, Pt::new(q.x + o * n.x, q.y + o * n.y)));
                    if covered {
                        lo = lo.min(s);
                        hi = hi.max(s);
                    }
                    s += step;
                }
                if lo > hi {
                    bail!("the slit's line does not cross the ring");
                }
                (lo, hi)
            }
        };
        let s1 = s_in - margin;
        let p1 = on_line(s1);
        let fall = solve_fall(logo.dot_c, p1, d, g, unit);
        if fall.impact {
            notes.push("the dot sits above the slit's line: it hops, then lands on the slit".into());
        }
        let mut plan = Self {
            variant: p.variant,
            color: if p.variant == Variant::Roll { ColorMode::None } else { p.color },
            frame,
            total: 0.0,
            notes,
            g,
            r,
            dot_c: logo.dot_c,
            c,
            d,
            roll_a,
            s1,
            fall,
            top,
            s_exit: 0.0,
            v_exit: 0.0,
            p_exit: Pt::new(0.0, 0.0),
            t_off: 0.0,
            ring_c: c,
            ro,
            ri,
            rp: ri - r,
            sgn: if d.x >= 0.0 { -1.0 } else { 1.0 },
            s_e: 0.0,
            v_e: 0.0,
            w1: 0.0,
            w2: 0.0,
            t_b: 0.0,
            t_c: 0.0,
            t_d: 0.0,
            th_in: 0.0,
            th_b_end: 0.0,
            th_x: 0.0,
            ease: p.ease,
            s_x: 0.0,
            v_x: 0.0,
            mix: (p.mix_start, p.mix_end),
            marks: Vec::new(),
        };
        if p.variant == Variant::Roll && p.color != ColorMode::None {
            plan.notes.push("colour changes need the spin: the roll keeps the dot's colour".into());
        }
        let v0 = plan.fall.v_after;
        let along = |v: f64, len: f64| (-v + (v * v + 2.0 * roll_a * len).sqrt()) / roll_a;

        let mut marks = vec![HOLD_START, HOLD_START + plan.fall.t];
        match p.variant {
            Variant::Roll => {
                plan.s_exit = s_out + 0.005 * unit;
                let t_roll = along(v0, plan.s_exit - s1);
                plan.v_exit = v0 + roll_a * t_roll;
                plan.p_exit = on_line(plan.s_exit);
                plan.t_off =
                    time_off_frame(plan.p_exit, Pt::new(plan.v_exit * d.x, plan.v_exit * d.y), g, frame, 1.5 * r);
                for dt in [t_roll, plan.t_off, GAP, t_drop, SETTLE, HOLD_END] {
                    marks.push(marks[marks.len() - 1] + dt);
                }
            }
            Variant::Spin => {
                if plan.rp <= 0.0 {
                    bail!("the dot is wider than the ring's hole: it cannot spin inside; use the roll");
                }
                let rp = plan.rp;
                plan.s_e = -rp;
                let t_in = along(v0, plan.s_e - s1);
                plan.v_e = v0 + roll_a * t_in;
                plan.w1 = p.start_speed * plan.v_e / rp;
                plan.t_b = p.dip * rp * 27.0 / (4.0 * plan.v_e);
                plan.th_in = (-d.y).atan2(-d.x);
                let sgn = plan.sgn;
                plan.th_b_end = plan.th_in + sgn * plan.w1 * plan.t_b / 2.0;
                plan.w2 = p.spin_rps * TAU;
                plan.v_x = rp * plan.w2;
                plan.t_d = p.dip * rp * 27.0 / (4.0 * plan.v_x);
                plan.th_x = plan.th_in + sgn * (std::f64::consts::PI + TAU * p.loops.max(1) as f64);
                let th_d_start = plan.th_x - sgn * plan.w2 * plan.t_d / 2.0;
                let th_c = sgn * (th_d_start - plan.th_b_end);
                if th_c <= 0.0 {
                    bail!("not enough room for a lap: raise loops");
                }
                plan.t_c = th_c / (plan.w1 + (plan.w2 - plan.w1) / (p.ease + 1.0));
                plan.s_x = rp;
                let s_out2 = ro + 20.0 * k;
                let t_sl = along(plan.v_x, s_out2 - plan.s_x);
                plan.v_exit = plan.v_x + roll_a * t_sl;
                plan.s_exit = s_out2;
                plan.p_exit = on_line(s_out2);
                plan.t_off =
                    time_off_frame(plan.p_exit, Pt::new(plan.v_exit * d.x, plan.v_exit * d.y), g, frame, 1.5 * r);
                for dt in [t_in, plan.t_b, plan.t_c, plan.t_d, t_sl, plan.t_off, GAP, t_drop, SETTLE, HOLD_END] {
                    marks.push(marks[marks.len() - 1] + dt);
                }
            }
        }
        plan.total = marks[marks.len() - 1];
        plan.marks = marks;
        Ok(plan)
    }

    fn on_line(&self, s: f64) -> Pt {
        Pt::new(self.c.x + s * self.d.x, self.c.y + s * self.d.y)
    }

    fn polar(&self, rad: f64, th: f64) -> Pt {
        Pt::new(self.c.x + rad * th.cos(), self.c.y + rad * th.sin())
    }

    fn lap_angle(&self, u: f64) -> f64 {
        self.w1 * u + (self.w2 - self.w1) * self.t_c * (u / self.t_c).powf(self.ease + 1.0) / (self.ease + 1.0)
    }

    /// Centre, squash (sy, sx), visibility; `moving` = rolling or flying (it turns on itself).
    fn pos(&self, t: f64) -> (Pt, f64, f64, bool, bool) {
        let m = &self.marks;
        let r = self.r;
        let rest = |sy: f64, sx: f64| (Pt::new(self.dot_c.x, self.dot_c.y + r * (1.0 - sy)), sy, sx, true, false);
        if t < m[0] {
            let u = ((t - (m[0] - CROUCH)) / CROUCH).max(0.0);
            let k = (std::f64::consts::PI * u).sin();
            return rest(1.0 - 0.12 * k, 1.0 + 0.08 * k);
        }
        if t < m[1] {
            let u = t - m[0];
            let f = &self.fall;
            return (
                Pt::new(self.dot_c.x + f.vx * u, self.dot_c.y + f.vy * u + self.g * u * u / 2.0),
                1.0,
                1.0,
                true,
                true,
            );
        }
        // the end of the loop: gap, drop onto the i, settle, hold
        let n = m.len();
        let (t_gap, t_drop_end, t_settle_end) = (m[n - 5], m[n - 3], m[n - 2]);
        let t_out_end = m[n - 5];
        if t >= t_out_end {
            if t < m[n - 4] {
                return (Pt::new(self.dot_c.x, self.top), 1.0, 1.0, false, false);
            }
            if t < t_drop_end {
                let u = t - m[n - 4];
                return (Pt::new(self.dot_c.x, self.top + self.g * u * u / 2.0), 1.0, 1.0, true, false);
            }
            if t < t_settle_end {
                let u = (t - t_drop_end) / SETTLE;
                let k = (-5.0 * u).exp() * (3.0 * std::f64::consts::PI * u).cos();
                return rest(1.0 - 0.22 * k, 1.0 + 0.16 * k);
            }
            let _ = t_gap;
            return rest(1.0, 1.0);
        }
        // leaving: free flight from the slit's exit until off the frame
        let t_flight = m[n - 6];
        if t >= t_flight {
            let u = t - t_flight;
            let v = self.v_exit;
            let p = Pt::new(self.p_exit.x + v * self.d.x * u, self.p_exit.y + v * self.d.y * u + self.g * u * u / 2.0);
            return (p, 1.0, 1.0, true, true);
        }
        let impact = |u: f64| {
            if self.fall.impact && u < IMPACT {
                let k = (std::f64::consts::PI * u / IMPACT).sin();
                (1.0 - 0.18 * k, 1.0 + 0.12 * k)
            } else {
                (1.0, 1.0)
            }
        };
        match self.variant {
            Variant::Roll => {
                let u = t - m[1];
                let s = self.s1 + self.fall.v_after * u + self.roll_a * u * u / 2.0;
                let (sy, sx) = impact(u);
                (self.on_line(s), sy, sx, true, true)
            }
            Variant::Spin => {
                let (sgn, rp) = (self.sgn, self.rp);
                if t < m[2] {
                    let u = t - m[1];
                    let (sy, sx) = impact(u);
                    return (
                        self.on_line(self.s1 + self.fall.v_after * u + self.roll_a * u * u / 2.0),
                        sy,
                        sx,
                        true,
                        true,
                    );
                }
                if t < m[3] {
                    let tau = (t - m[2]) / self.t_b;
                    let rad = rp - self.v_e * self.t_b * tau * (1.0 - tau).powi(2);
                    let th = self.th_in + sgn * self.w1 * self.t_b * tau * tau / 2.0;
                    return (self.polar(rad, th), 1.0, 1.0, true, true);
                }
                if t < m[4] {
                    return (self.polar(rp, self.th_b_end + sgn * self.lap_angle(t - m[3])), 1.0, 1.0, true, true);
                }
                if t < m[5] {
                    let tau = (t - m[4]) / self.t_d;
                    let rad = rp - self.v_x * self.t_d * tau * tau * (1.0 - tau);
                    let th = self.th_x - sgn * self.w2 * self.t_d * (1.0 - tau).powi(2) / 2.0;
                    return (self.polar(rad, th), 1.0, 1.0, true, true);
                }
                let u = t - m[5];
                (self.on_line(self.s_x + self.v_x * u + self.roll_a * u * u / 2.0), 1.0, 1.0, true, true)
            }
        }
    }

    fn mix_at(&self, t: f64) -> f64 {
        if self.color == ColorMode::None || self.variant != Variant::Spin {
            return 0.0;
        }
        let m = &self.marks;
        let (laps0, laps1, gone) = (m[3], m[4], m[m.len() - 5]);
        if t < laps0 || t >= gone {
            return 0.0;
        }
        if t >= laps1 {
            return 1.0;
        }
        let u = (t - laps0) / (laps1 - laps0);
        let u = ((u - self.mix.0) / (self.mix.1 - self.mix.0)).clamp(0.0, 1.0);
        u * u * (3.0 - 2.0 * u)
    }

    /// The dot at `rate` samples per second, its own turn added up from the distance it rolls.
    pub fn samples(&self, rate: f64) -> Vec<DotState> {
        let n = (self.total * rate).round() as usize;
        let mut out = Vec::with_capacity(n);
        let (mut rot, mut prev): (f64, Option<Pt>) = (0.0, None);
        let mut edge = 0.0;
        for i in 0..n {
            let t = i as f64 / rate;
            let (p, sy, sx, visible, moving) = self.pos(t);
            if moving {
                if let Some(q) = prev {
                    rot += ((p.x - q.x).hypot(p.y - q.y) / self.r).to_degrees();
                }
                prev = Some(p);
            } else {
                prev = None;
                if !visible || t < self.marks[0] {
                    rot = 0.0;
                }
            }
            let mix = self.mix_at(t);
            if mix > 0.0 && mix < 1.0 {
                edge = (p.y - self.c.y).atan2(p.x - self.c.x).to_degrees();
            }
            out.push(DotState { x: p.x, y: p.y, rot, sx, sy, visible, mix, edge });
        }
        out
    }

    /// The slit as drawn: a point on its axis, its direction, its half-width.
    pub fn slit(&self) -> (Pt, Pt, f64) {
        (self.c, self.d, self.r)
    }

    /// True where the slit cuts the ring.
    pub fn in_slit(&self, p: Pt) -> bool {
        let (dx, dy) = (p.x - self.c.x, p.y - self.c.y);
        (dx * self.d.y - dy * self.d.x).abs() < self.r
    }

    /// True where the ring is drawn, slit cut out.
    pub fn in_ring(&self, logo: &Logo, p: Pt) -> bool {
        if self.in_slit(p) {
            return false;
        }
        match self.variant {
            Variant::Roll => logo.geo.inside(&logo.ring, p),
            Variant::Spin => {
                let r = (p.x - self.ring_c.x).hypot(p.y - self.ring_c.y);
                r <= self.ro && r >= self.ri
            }
        }
    }

    /// Samples where the dot's outline overlaps the ring as drawn (it should never).
    pub fn collisions(&self, logo: &Logo, samples: &[DotState], rate: f64) -> usize {
        let dsh = &logo.geo.shapes[logo.dot];
        let outline: Vec<Pt> = dsh
            .subpaths
            .iter()
            .flat_map(|&k| logo.geo.subpaths[k].poly.iter().step_by(2).copied())
            .map(|q| Pt::new(0.97 * (q.x - logo.dot_c.x), 0.97 * (q.y - logo.dot_c.y)))
            .collect();
        let (t0, t1) = (self.marks[1], self.marks[self.marks.len() - 6]);
        samples
            .iter()
            .enumerate()
            .filter(|(i, s)| {
                let t = *i as f64 / rate;
                s.visible && t >= t0 && t < t1
            })
            .filter(|(_, s)| {
                let (c, si) = (s.rot.to_radians().cos(), s.rot.to_radians().sin());
                outline.iter().any(|q| {
                    let p = Pt::new(s.x + q.x * c - q.y * si, s.y + q.x * si + q.y * c);
                    self.in_ring(logo, p)
                })
            })
            .count()
    }
}
