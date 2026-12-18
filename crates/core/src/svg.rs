//! Reading a logo SVG: its viewBox and every `<path>`, with each path's `d` turned into
//! absolute segments (lines, quadratic and cubic curves). Arcs become cubic curves.

use anyhow::{bail, Context, Result};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pt {
    pub x: f64,
    pub y: f64,
}

impl Pt {
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Seg {
    Move(Pt),
    Line(Pt),
    Quad(Pt, Pt),
    Cubic(Pt, Pt, Pt),
    Close,
}

#[derive(Clone, Debug)]
pub struct SvgPath {
    /// The fill as written, upper case (`#FF6B00`).
    pub fill: String,
    pub segs: Vec<Seg>,
}

#[derive(Clone, Debug)]
pub struct SvgDoc {
    pub view_box: [f64; 4],
    pub paths: Vec<SvgPath>,
}

fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let key = format!(" {name}=\"");
    let start = tag.find(&key)? + key.len();
    let end = tag[start..].find('"')? + start;
    Some(&tag[start..end])
}

pub fn parse_svg(text: &str) -> Result<SvgDoc> {
    let svg_start = text.find("<svg").context("no <svg> element")?;
    let svg_tag = &text[svg_start..text[svg_start..].find('>').map_or(text.len(), |e| svg_start + e)];
    let view_box = attr(svg_tag, "viewBox").context("the <svg> element has no viewBox")?;
    let vb: Vec<f64> = view_box
        .split([' ', ','])
        .filter(|s| !s.is_empty())
        .map(str::parse)
        .collect::<Result<_, _>>()
        .context("the viewBox is not four numbers")?;
    let [x, y, w, h] = vb[..] else { bail!("the viewBox is not four numbers") };

    for unsupported in ["<rect", "<circle", "<ellipse", "<polygon", "<text", "<use"] {
        if text.contains(unsupported) {
            bail!(
                "the logo uses {}>: convert every shape and text to paths (outline) before importing",
                &unsupported[1..]
            );
        }
    }

    let mut paths = Vec::new();
    let mut rest = text;
    while let Some(i) = rest.find("<path") {
        let tag_end = rest[i..].find('>').map_or(rest.len(), |e| i + e);
        let tag = &rest[i..tag_end];
        let d = attr(tag, "d").context("a <path> has no d attribute")?;
        let fill = attr(tag, "fill").unwrap_or("#000000").to_uppercase();
        let segs = parse_d(d).with_context(|| format!("path filled {fill}"))?;
        paths.push(SvgPath { fill, segs });
        rest = &rest[tag_end..];
    }
    if paths.is_empty() {
        bail!("the logo has no <path>");
    }
    Ok(SvgDoc { view_box: [x, y, w, h], paths })
}

struct Lexer<'a> {
    s: &'a [u8],
    i: usize,
}

impl Lexer<'_> {
    fn skip(&mut self) {
        while self.i < self.s.len() && (self.s[self.i].is_ascii_whitespace() || self.s[self.i] == b',') {
            self.i += 1;
        }
    }
    fn command(&mut self) -> Option<u8> {
        self.skip();
        let c = *self.s.get(self.i)?;
        if c.is_ascii_alphabetic() && c != b'e' && c != b'E' {
            self.i += 1;
            Some(c)
        } else {
            None
        }
    }
    fn has_number(&mut self) -> bool {
        self.skip();
        matches!(self.s.get(self.i), Some(c) if c.is_ascii_digit() || *c == b'-' || *c == b'+' || *c == b'.')
    }
    fn number(&mut self) -> Result<f64> {
        self.skip();
        let start = self.i;
        let s = self.s;
        if matches!(s.get(self.i), Some(b'-' | b'+')) {
            self.i += 1;
        }
        let mut dot = false;
        while let Some(&c) = s.get(self.i) {
            if c.is_ascii_digit() {
                self.i += 1;
            } else if c == b'.' && !dot {
                dot = true;
                self.i += 1;
            } else {
                break;
            }
        }
        if matches!(s.get(self.i), Some(b'e' | b'E')) {
            self.i += 1;
            if matches!(s.get(self.i), Some(b'-' | b'+')) {
                self.i += 1;
            }
            while matches!(s.get(self.i), Some(c) if c.is_ascii_digit()) {
                self.i += 1;
            }
        }
        std::str::from_utf8(&s[start..self.i])?.parse().with_context(|| format!("bad number at {start}"))
    }
    fn flag(&mut self) -> Result<bool> {
        self.skip();
        match self.s.get(self.i) {
            Some(b'0') => {
                self.i += 1;
                Ok(false)
            }
            Some(b'1') => {
                self.i += 1;
                Ok(true)
            }
            _ => bail!("bad arc flag at {}", self.i),
        }
    }
}

/// `d` to absolute segments.
pub fn parse_d(d: &str) -> Result<Vec<Seg>> {
    let mut lx = Lexer { s: d.as_bytes(), i: 0 };
    let mut out = Vec::new();
    let (mut cur, mut start) = (Pt::new(0.0, 0.0), Pt::new(0.0, 0.0));
    let mut last_ctrl: Option<(u8, Pt)> = None; // for S and T
    let mut cmd = lx.command().context("path data does not start with a command")?;
    loop {
        let rel = cmd.is_ascii_lowercase();
        let up = cmd.to_ascii_uppercase();
        let at = |p: Pt, cur: Pt| if rel { Pt::new(cur.x + p.x, cur.y + p.y) } else { p };
        match up {
            b'M' => {
                let p = at(Pt::new(lx.number()?, lx.number()?), cur);
                out.push(Seg::Move(p));
                cur = p;
                start = p;
                last_ctrl = None;
                // further pairs are lines
                cmd = if rel { b'l' } else { b'L' };
                if !lx.has_number() {
                    match lx.command() {
                        Some(c) => {
                            cmd = c;
                            continue;
                        }
                        None => break,
                    }
                }
                continue;
            }
            b'L' => {
                let p = at(Pt::new(lx.number()?, lx.number()?), cur);
                out.push(Seg::Line(p));
                cur = p;
                last_ctrl = None;
            }
            b'H' => {
                let x = lx.number()?;
                cur = Pt::new(if rel { cur.x + x } else { x }, cur.y);
                out.push(Seg::Line(cur));
                last_ctrl = None;
            }
            b'V' => {
                let y = lx.number()?;
                cur = Pt::new(cur.x, if rel { cur.y + y } else { y });
                out.push(Seg::Line(cur));
                last_ctrl = None;
            }
            b'Q' | b'T' => {
                let c = if up == b'Q' {
                    at(Pt::new(lx.number()?, lx.number()?), cur)
                } else {
                    match last_ctrl {
                        Some((b'Q', q)) => Pt::new(2.0 * cur.x - q.x, 2.0 * cur.y - q.y),
                        _ => cur,
                    }
                };
                let p = at(Pt::new(lx.number()?, lx.number()?), cur);
                out.push(Seg::Quad(c, p));
                cur = p;
                last_ctrl = Some((b'Q', c));
            }
            b'C' | b'S' => {
                let c1 = if up == b'C' {
                    at(Pt::new(lx.number()?, lx.number()?), cur)
                } else {
                    match last_ctrl {
                        Some((b'C', q)) => Pt::new(2.0 * cur.x - q.x, 2.0 * cur.y - q.y),
                        _ => cur,
                    }
                };
                let c2 = at(Pt::new(lx.number()?, lx.number()?), cur);
                let p = at(Pt::new(lx.number()?, lx.number()?), cur);
                out.push(Seg::Cubic(c1, c2, p));
                cur = p;
                last_ctrl = Some((b'C', c2));
            }
            b'A' => {
                let (rx, ry, rot) = (lx.number()?, lx.number()?, lx.number()?);
                let (large, sweep) = (lx.flag()?, lx.flag()?);
                let p = at(Pt::new(lx.number()?, lx.number()?), cur);
                arc_to_cubics(cur, p, rx, ry, rot, large, sweep, &mut out);
                cur = p;
                last_ctrl = None;
            }
            b'Z' => {
                out.push(Seg::Close);
                cur = start;
                last_ctrl = None;
                match lx.command() {
                    Some(c) => {
                        cmd = c;
                        continue;
                    }
                    None => break,
                }
            }
            _ => bail!("unsupported path command {}", cmd as char),
        }
        if lx.has_number() {
            continue; // implicit repeat of the same command
        }
        match lx.command() {
            Some(c) => cmd = c,
            None => break,
        }
    }
    Ok(out)
}

/// SVG endpoint arc to cubic curves, at most a quarter turn each.
#[allow(clippy::too_many_arguments)]
fn arc_to_cubics(p0: Pt, p1: Pt, rx: f64, ry: f64, rot_deg: f64, large: bool, sweep: bool, out: &mut Vec<Seg>) {
    let (mut rx, mut ry) = (rx.abs(), ry.abs());
    if rx == 0.0 || ry == 0.0 {
        out.push(Seg::Line(p1));
        return;
    }
    let phi = rot_deg.to_radians();
    let (cp, sp) = (phi.cos(), phi.sin());
    let dx = (p0.x - p1.x) / 2.0;
    let dy = (p0.y - p1.y) / 2.0;
    let x1 = cp * dx + sp * dy;
    let y1 = -sp * dx + cp * dy;
    let lam = (x1 * x1) / (rx * rx) + (y1 * y1) / (ry * ry);
    if lam > 1.0 {
        rx *= lam.sqrt();
        ry *= lam.sqrt();
    }
    let num = rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1;
    let den = rx * rx * y1 * y1 + ry * ry * x1 * x1;
    let mut k = (num / den).max(0.0).sqrt();
    if large == sweep {
        k = -k;
    }
    let cxp = k * rx * y1 / ry;
    let cyp = -k * ry * x1 / rx;
    let cx = cp * cxp - sp * cyp + (p0.x + p1.x) / 2.0;
    let cy = sp * cxp + cp * cyp + (p0.y + p1.y) / 2.0;
    let ang = |ux: f64, uy: f64, vx: f64, vy: f64| (ux * vy - uy * vx).atan2(ux * vx + uy * vy);
    let t1 = ang(1.0, 0.0, (x1 - cxp) / rx, (y1 - cyp) / ry);
    let mut dt = ang((x1 - cxp) / rx, (y1 - cyp) / ry, (-x1 - cxp) / rx, (-y1 - cyp) / ry);
    if !sweep && dt > 0.0 {
        dt -= std::f64::consts::TAU;
    } else if sweep && dt < 0.0 {
        dt += std::f64::consts::TAU;
    }
    let n = (dt.abs() / std::f64::consts::FRAC_PI_2).ceil().max(1.0) as usize;
    let step = dt / n as f64;
    let alpha = 4.0 / 3.0 * (step / 4.0).tan();
    let point = |t: f64| {
        let (c, s) = (t.cos(), t.sin());
        Pt::new(cx + rx * c * cp - ry * s * sp, cy + rx * c * sp + ry * s * cp)
    };
    let deriv = |t: f64| {
        let (c, s) = (t.cos(), t.sin());
        Pt::new(-rx * s * cp - ry * c * sp, -rx * s * sp + ry * c * cp)
    };
    for i in 0..n {
        let a = t1 + step * i as f64;
        let b = a + step;
        let (pa, pb, da, db) = (point(a), point(b), deriv(a), deriv(b));
        let c1 = Pt::new(pa.x + alpha * da.x, pa.y + alpha * da.y);
        let c2 = Pt::new(pb.x - alpha * db.x, pb.y - alpha * db.y);
        let end = if i + 1 == n { p1 } else { pb };
        out.push(Seg::Cubic(c1, c2, end));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn parses_quads_lines_and_relative_commands() {
        let segs = parse_d("M10 20Q30 40 50 60L70 80h10v-5zm1 1l2 2").unwrap();
        assert!(matches!(segs[0], Seg::Move(p) if p == Pt::new(10.0, 20.0)));
        assert!(matches!(segs[3], Seg::Line(p) if p == Pt::new(80.0, 80.0)));
        assert!(matches!(segs[4], Seg::Line(p) if p == Pt::new(80.0, 75.0)));
        assert!(matches!(segs[6], Seg::Move(p) if p == Pt::new(11.0, 21.0)));
        assert!(matches!(segs[7], Seg::Line(p) if p == Pt::new(13.0, 23.0)));
    }

    #[test]
    fn arc_ends_where_asked() {
        let segs = parse_d("M0 0A10 10 0 1 1 20 0").unwrap();
        assert!(matches!(segs.last(), Some(Seg::Cubic(_, _, p)) if (p.x - 20.0).abs() < 1e-9));
    }
}
