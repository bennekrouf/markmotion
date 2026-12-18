//! Finding what moves in a logo and measuring it: the dot (a small round shape floating
//! over a stem, like the dot of an i), the ring it can roll into, and the slit through the
//! ring. Everything is measured from the file; nothing is specific to one logo.

use crate::geom::Geometry;
use crate::svg::{Pt, SvgDoc};
use anyhow::{bail, Result};
use std::f64::consts::{PI, TAU};

#[derive(Clone, Debug)]
pub struct Logo {
    pub doc: SvgDoc,
    pub geo: Geometry,
    /// Bounding box of everything drawn.
    pub bbox: [f64; 4],
    pub dot: usize,
    pub stem: usize,
    pub dot_c: Pt,
    /// Largest distance from the dot's centre to its outline: the width it needs to roll.
    pub dot_r: f64,
    pub dot_round: f64,
    pub ring: Vec<usize>,
    pub ring_c: Pt,
    pub ro: f64,
    pub ri: f64,
    /// A point on the slit's axis: the middle between its two mouths, or the ring's centre.
    pub slit_c: Pt,
    /// Direction the dot travels through the slit (unit vector, going down).
    pub dir: Pt,
    /// Width of the slit as drawn, if the ring has one.
    pub slit_drawn: Option<f64>,
    pub warnings: Vec<String>,
}

impl Logo {
    pub fn height(&self) -> f64 {
        self.bbox[3] - self.bbox[1]
    }
    pub fn width(&self) -> f64 {
        self.bbox[2] - self.bbox[0]
    }
    pub fn slit_width(&self) -> f64 {
        2.0 * self.dot_r
    }
    pub fn slope(&self) -> f64 {
        self.dir.y.atan2(self.dir.x)
    }
}

fn find_dot(geo: &Geometry) -> Option<(usize, usize)> {
    let mut best: Option<(usize, usize, f64)> = None;
    for (di, d) in geo.shapes.iter().enumerate() {
        if d.has_hole() || d.width() <= 0.0 {
            continue;
        }
        let aspect = d.height() / d.width();
        if !(0.6..=1.6).contains(&aspect) {
            continue;
        }
        let c = d.center();
        for (si, s) in geo.shapes.iter().enumerate() {
            if si == di || s.fill != d.fill {
                continue;
            }
            let gap = s.bbox[1] - d.bbox[3];
            let under = c.x >= s.bbox[0] && c.x <= s.bbox[2];
            let fits = under && gap >= -1e-6 && gap < 1.5 * d.height() && s.height() > 1.5 * d.height();
            if fits && best.is_none_or(|(_, _, a)| d.area < a) {
                best = Some((di, si, d.area));
            }
        }
    }
    best.map(|(d, s, _)| (d, s))
}

pub fn analyze(doc: SvgDoc, slit_angle_deg: Option<f64>) -> Result<Logo> {
    let geo = Geometry::from_svg(&doc);
    let all: Vec<usize> = (0..geo.shapes.len()).collect();
    let bbox = geo.bbox(&all);
    let mut warnings = Vec::new();

    let Some((dot, stem)) = find_dot(&geo) else {
        bail!("no dot found: MarkMotion looks for a small round shape just above a taller one, like the dot of an i");
    };
    let dsh = &geo.shapes[dot];
    let dot_c = dsh.center();
    let (mut rmin, mut rmax) = (f64::MAX, 0.0_f64);
    for &k in &dsh.subpaths {
        for p in &geo.subpaths[k].poly {
            let r = (p.x - dot_c.x).hypot(p.y - dot_c.y);
            rmin = rmin.min(r);
            rmax = rmax.max(r);
        }
    }
    let dot_round = rmin / rmax;
    if dot_round < 0.9 {
        warnings.push(format!(
            "the dot is not round (narrowest {:.0}% of its widest): it will tumble as it rolls",
            dot_round * 100.0
        ));
    }

    // The ring: shapes in another colour than the dot; else the shape with a hole nearest the dot.
    let mut ring: Vec<usize> =
        geo.shapes.iter().enumerate().filter(|(i, s)| *i != dot && s.fill != dsh.fill).map(|(i, _)| i).collect();
    if ring.is_empty() {
        let near = geo.shapes.iter().enumerate().filter(|(i, s)| *i != dot && s.has_hole()).min_by(|a, b| {
            let da = (a.1.center().x - dot_c.x).abs();
            let db = (b.1.center().x - dot_c.x).abs();
            da.total_cmp(&db)
        });
        match near {
            Some((i, _)) => ring.push(i),
            None => bail!("no ring found: MarkMotion needs a ring-shaped letter or mark for the dot to roll into"),
        }
        warnings.push("one colour only: the ring was taken as the closed letter nearest the dot".into());
    }
    let rb = geo.bbox(&ring);
    let ring_c = Pt::new((rb[0] + rb[2]) / 2.0, (rb[1] + rb[3]) / 2.0);
    let ro = ((rb[2] - rb[0]) + (rb[3] - rb[1])) / 4.0;

    // Inner radius: from the centre outwards, the first distance that meets the ring.
    let step = ro / 400.0;
    let mut hits: Vec<f64> = Vec::new();
    for k in 0..72 {
        let a = k as f64 * TAU / 72.0;
        let mut r = 0.0;
        while r < ro * 1.2 {
            if geo.inside(&ring, Pt::new(ring_c.x + r * a.cos(), ring_c.y + r * a.sin())) {
                hits.push(r);
                break;
            }
            r += step;
        }
    }
    if hits.len() < 36 {
        bail!("the ring could not be measured: it is not closed enough around its centre");
    }
    hits.sort_by(f64::total_cmp);
    let ri = hits[hits.len() / 2];

    // Slit: gaps in the ring at mid-radius.
    let rm = (ri + ro) / 2.0;
    let n = 720;
    let empty: Vec<bool> = (0..n)
        .map(|k| {
            let a = k as f64 * TAU / n as f64;
            !geo.inside(&ring, Pt::new(ring_c.x + rm * a.cos(), ring_c.y + rm * a.sin()))
        })
        .collect();
    let mut gaps: Vec<(f64, f64)> = Vec::new(); // (centre angle, angular width)
    if empty.iter().any(|e| !e) {
        let first_full = empty.iter().position(|e| !e).unwrap_or(0);
        let mut k = 0;
        while k < n {
            let i = (first_full + k) % n;
            if empty[i] {
                let mut len = 0;
                while len < n && empty[(i + len) % n] {
                    len += 1;
                }
                let centre = (i as f64 + (len as f64 - 1.0) / 2.0) * TAU / n as f64;
                gaps.push((centre % TAU, len as f64 * TAU / n as f64));
                k += len;
            } else {
                k += 1;
            }
        }
    }
    let towards_dot = (dot_c.y - ring_c.y).atan2(dot_c.x - ring_c.x);
    let ang_dist = |a: f64, b: f64| {
        let d = (a - b).rem_euclid(TAU);
        d.min(TAU - d)
    };
    let mut slit_c = ring_c;
    let (dir, slit_drawn) = if let Some(deg) = slit_angle_deg {
        let a = deg.to_radians();
        let side = if dot_c.x <= ring_c.x { 1.0 } else { -1.0 };
        (Pt::new(side * a.cos(), a.sin()), None)
    } else if gaps.len() == 2 && (ang_dist(gaps[0].0, gaps[1].0) - PI).abs() < 0.35 {
        // The entry mouth is the gap facing the dot; the dot travels from it through the centre.
        let entry = if ang_dist(gaps[0].0, towards_dot) < ang_dist(gaps[1].0, towards_dot) { gaps[0] } else { gaps[1] };
        let exit = if entry.0 == gaps[0].0 { gaps[1] } else { gaps[0] };
        let pa = Pt::new(ring_c.x + rm * entry.0.cos(), ring_c.y + rm * entry.0.sin());
        let pb = Pt::new(ring_c.x + rm * exit.0.cos(), ring_c.y + rm * exit.0.sin());
        slit_c = Pt::new((pa.x + pb.x) / 2.0, (pa.y + pb.y) / 2.0);
        let len = (pb.x - pa.x).hypot(pb.y - pa.y);
        let mut d = Pt::new((pb.x - pa.x) / len, (pb.y - pa.y) / len);
        if d.y < 0.0 {
            warnings.push("the slit climbs from the dot's side: the dot enters by the lower mouth".into());
            d = Pt::new(-d.x, -d.y);
        }
        (d, Some(2.0 * rm * (entry.1 / 2.0).sin()))
    } else {
        if !gaps.is_empty() {
            warnings.push(format!("{} gaps in the ring, not one straight slit: a new slit is cut at 33°", gaps.len()));
        }
        let side = if dot_c.x <= ring_c.x { 1.0 } else { -1.0 };
        let a = 33_f64.to_radians();
        (Pt::new(side * a.cos(), a.sin()), None)
    };
    if dir.y < 0.05 {
        bail!("the slit is almost flat or climbs: the dot could not roll down it");
    }
    if let Some(w) = slit_drawn {
        if w < 2.0 * rmax * 0.98 {
            warnings.push(format!(
                "the slit is {:.0} wide, the dot {:.0}: it is widened to the dot's width",
                w,
                2.0 * rmax
            ));
        }
    }
    let rp = ri - rmax;
    if rp <= 0.0 {
        warnings.push("the dot is wider than the ring's hole: it cannot run around inside it".into());
    } else if rp < 0.8 * rmax {
        warnings.push(format!(
            "the ring's hole is small for the dot (it runs on a circle of {:.0}, under its own width): the spin will barely show",
            rp
        ));
    }

    Ok(Logo {
        doc,
        geo,
        bbox,
        dot,
        stem,
        dot_c,
        dot_r: rmax,
        dot_round,
        ring,
        ring_c,
        ro,
        ri,
        slit_c,
        dir,
        slit_drawn,
        warnings,
    })
}
