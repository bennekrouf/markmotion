//! Shapes of a logo: every subpath flattened to a polygon, grouped into shapes (an outer
//! contour and the holes inside it), with the tests the analysis needs.

use crate::svg::{Pt, Seg, SvgDoc};

#[derive(Clone, Debug)]
pub struct Subpath {
    /// Index of the `<path>` it comes from.
    pub path: usize,
    pub segs: Vec<Seg>,
    pub poly: Vec<Pt>,
    pub bbox: [f64; 4],
}

#[derive(Clone, Debug)]
pub struct Shape {
    pub fill: String,
    pub path: usize,
    /// Outer contour first, then its holes (indices into `Geometry::subpaths`).
    pub subpaths: Vec<usize>,
    pub bbox: [f64; 4],
    pub area: f64,
}

impl Shape {
    pub fn has_hole(&self) -> bool {
        self.subpaths.len() > 1
    }
    pub fn width(&self) -> f64 {
        self.bbox[2] - self.bbox[0]
    }
    pub fn height(&self) -> f64 {
        self.bbox[3] - self.bbox[1]
    }
    pub fn center(&self) -> Pt {
        Pt::new((self.bbox[0] + self.bbox[2]) / 2.0, (self.bbox[1] + self.bbox[3]) / 2.0)
    }
}

#[derive(Clone, Debug)]
pub struct Geometry {
    pub subpaths: Vec<Subpath>,
    pub shapes: Vec<Shape>,
    pub fills: Vec<String>,
}

const STEPS: usize = 16;

fn flatten(segs: &[Seg]) -> Vec<Pt> {
    let mut pts = Vec::new();
    let mut cur = Pt::new(0.0, 0.0);
    for s in segs {
        match *s {
            Seg::Move(p) | Seg::Line(p) => {
                pts.push(p);
                cur = p;
            }
            Seg::Quad(c, p) => {
                for i in 1..=STEPS {
                    let t = i as f64 / STEPS as f64;
                    let u = 1.0 - t;
                    pts.push(Pt::new(
                        u * u * cur.x + 2.0 * u * t * c.x + t * t * p.x,
                        u * u * cur.y + 2.0 * u * t * c.y + t * t * p.y,
                    ));
                }
                cur = p;
            }
            Seg::Cubic(c1, c2, p) => {
                for i in 1..=STEPS {
                    let t = i as f64 / STEPS as f64;
                    let u = 1.0 - t;
                    let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
                    pts.push(Pt::new(
                        a * cur.x + b * c1.x + c * c2.x + d * p.x,
                        a * cur.y + b * c1.y + c * c2.y + d * p.y,
                    ));
                }
                cur = p;
            }
            Seg::Close => {}
        }
    }
    pts
}

pub fn bbox_of(pts: &[Pt]) -> [f64; 4] {
    let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    for p in pts {
        b[0] = b[0].min(p.x);
        b[1] = b[1].min(p.y);
        b[2] = b[2].max(p.x);
        b[3] = b[3].max(p.y);
    }
    b
}

pub fn union_bbox(a: [f64; 4], b: [f64; 4]) -> [f64; 4] {
    [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
}

fn signed_area(poly: &[Pt]) -> f64 {
    let n = poly.len();
    (0..n)
        .map(|i| {
            let (a, b) = (poly[i], poly[(i + 1) % n]);
            a.x * b.y - b.x * a.y
        })
        .sum::<f64>()
        / 2.0
}

/// Winding number of `p` around one closed polygon.
pub fn winding(poly: &[Pt], p: Pt) -> i32 {
    let n = poly.len();
    let mut w = 0;
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        let side = (b.x - a.x) * (p.y - a.y) - (p.x - a.x) * (b.y - a.y);
        if a.y <= p.y {
            if b.y > p.y && side > 0.0 {
                w += 1;
            }
        } else if b.y <= p.y && side < 0.0 {
            w -= 1;
        }
    }
    w
}

impl Geometry {
    pub fn from_svg(doc: &SvgDoc) -> Self {
        let mut subpaths = Vec::new();
        for (pi, path) in doc.paths.iter().enumerate() {
            let mut cur: Vec<Seg> = Vec::new();
            let push = |segs: Vec<Seg>, subpaths: &mut Vec<Subpath>| {
                if segs.len() > 1 {
                    let poly = flatten(&segs);
                    if poly.len() > 2 {
                        let bbox = bbox_of(&poly);
                        subpaths.push(Subpath { path: pi, segs, poly, bbox });
                    }
                }
            };
            for s in &path.segs {
                if matches!(s, Seg::Move(_)) && !cur.is_empty() {
                    push(std::mem::take(&mut cur), &mut subpaths);
                }
                cur.push(*s);
            }
            push(cur, &mut subpaths);
        }

        // A subpath is a hole when another subpath of the same <path> holds it.
        let n = subpaths.len();
        let mut parent: Vec<Option<usize>> = vec![None; n];
        for i in 0..n {
            let probe = subpaths[i].poly[0];
            let mut best: Option<(usize, f64)> = None;
            for j in 0..n {
                if i == j || subpaths[i].path != subpaths[j].path {
                    continue;
                }
                let (bi, bj) = (subpaths[i].bbox, subpaths[j].bbox);
                let inside_box = bj[0] <= bi[0] && bj[1] <= bi[1] && bj[2] >= bi[2] && bj[3] >= bi[3];
                if inside_box && winding(&subpaths[j].poly, probe) != 0 {
                    let a = (bj[2] - bj[0]) * (bj[3] - bj[1]);
                    if best.is_none_or(|(_, ba)| a < ba) {
                        best = Some((j, a));
                    }
                }
            }
            parent[i] = best.map(|(j, _)| j);
        }
        let mut shapes = Vec::new();
        for i in 0..n {
            if parent[i].is_some() {
                continue;
            }
            let mut members = vec![i];
            members.extend((0..n).filter(|&k| parent[k] == Some(i)));
            let area = members.iter().map(|&k| signed_area(&subpaths[k].poly)).fold(0.0, |acc, a| {
                if acc == 0.0 {
                    a.abs()
                } else {
                    acc - a.abs()
                }
            });
            let path = subpaths[i].path;
            shapes.push(Shape {
                fill: doc.paths[path].fill.clone(),
                path,
                bbox: subpaths[i].bbox,
                subpaths: members,
                area,
            });
        }
        let mut fills: Vec<String> = Vec::new();
        for s in &shapes {
            if !fills.contains(&s.fill) {
                fills.push(s.fill.clone());
            }
        }
        Self { subpaths, shapes, fills }
    }

    /// Nonzero fill test over a set of shapes (each shape's own contours).
    pub fn inside(&self, shapes: &[usize], p: Pt) -> bool {
        shapes.iter().any(|&s| {
            let sh = &self.shapes[s];
            let b = sh.bbox;
            if p.x < b[0] || p.x > b[2] || p.y < b[1] || p.y > b[3] {
                return false;
            }
            sh.subpaths.iter().map(|&k| winding(&self.subpaths[k].poly, p)).sum::<i32>() != 0
        })
    }

    pub fn bbox(&self, shapes: &[usize]) -> [f64; 4] {
        shapes.iter().map(|&s| self.shapes[s].bbox).reduce(union_bbox).unwrap_or([0.0, 0.0, 0.0, 0.0])
    }
}
