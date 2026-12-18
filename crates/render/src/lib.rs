//! Drawing frames: the logo with its ring cut (or redrawn as a circle for the spin), and the
//! dot where the plan puts it, with motion blur from sub-frames.

pub mod http;
pub mod tools;
pub mod video;

use anyhow::{Context, Result};
use markmotion_core::svg::Seg;
use markmotion_core::{ColorMode, DotState, Logo, Plan, Variant};
use tiny_skia::{Color, FillRule, Mask, Paint, Path, PathBuilder, Pixmap, PixmapPaint, Rect, Transform};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Theme {
    Light,
    Dark,
}

fn hex(s: &str) -> [u8; 3] {
    let h = s.trim_start_matches('#');
    let v = |i: usize| u8::from_str_radix(h.get(i..i + 2).unwrap_or("00"), 16).unwrap_or(0);
    if h.len() == 3 {
        let d = |i: usize| u8::from_str_radix(&h[i..i + 1].repeat(2), 16).unwrap_or(0);
        return [d(0), d(1), d(2)];
    }
    [v(0), v(2), v(4)]
}

fn themed(rgb: [u8; 3], theme: Theme) -> [u8; 3] {
    let lum = (0.2126 * rgb[0] as f64 + 0.7152 * rgb[1] as f64 + 0.0722 * rgb[2] as f64) / 255.0;
    if theme == Theme::Dark && lum < 0.35 {
        [255, 255, 255]
    } else {
        rgb
    }
}

fn color(rgb: [u8; 3]) -> Color {
    Color::from_rgba8(rgb[0], rgb[1], rgb[2], 255)
}

fn paint(rgb: [u8; 3]) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(color(rgb));
    p.anti_alias = true;
    p
}

fn to_path(segs: &[Seg]) -> Option<Path> {
    let mut b = PathBuilder::new();
    for s in segs {
        match *s {
            Seg::Move(p) => b.move_to(p.x as f32, p.y as f32),
            Seg::Line(p) => b.line_to(p.x as f32, p.y as f32),
            Seg::Quad(c, p) => b.quad_to(c.x as f32, c.y as f32, p.x as f32, p.y as f32),
            Seg::Cubic(c1, c2, p) => {
                b.cubic_to(c1.x as f32, c1.y as f32, c2.x as f32, c2.y as f32, p.x as f32, p.y as f32)
            }
            Seg::Close => b.close(),
        }
    }
    b.finish()
}

fn shape_path(logo: &Logo, shape: usize) -> Option<Path> {
    let segs: Vec<Seg> =
        logo.geo.shapes[shape].subpaths.iter().flat_map(|&k| logo.geo.subpaths[k].segs.iter().copied()).collect();
    to_path(&segs)
}

pub struct Renderer<'a> {
    logo: &'a Logo,
    plan: &'a Plan,
    pub width: u32,
    pub height: u32,
    tf: Transform,
    background: Pixmap,
    dot_path: Path,
    dot_rgb: [u8; 3],
    ring_rgb: [u8; 3],
}

impl<'a> Renderer<'a> {
    pub fn new(logo: &'a Logo, plan: &'a Plan, width: u32, theme: Theme) -> Result<Self> {
        let [fx, fy, fw, fh] = plan.frame;
        let height = ((width as f64) * fh / fw).round() as u32 / 2 * 2;
        let k = width as f64 / fw;
        let tf = Transform::from_row(k as f32, 0.0, 0.0, k as f32, (-fx * k) as f32, (-fy * k) as f32);
        let mut bg = Pixmap::new(width, height).context("frame too large")?;
        bg.fill(color(if theme == Theme::Dark { [0x0F, 0x17, 0x2A] } else { [255, 255, 255] }));

        let ring_rgb = themed(hex(&logo.geo.shapes[logo.ring[0]].fill), theme);
        let dot_rgb = themed(hex(&logo.geo.shapes[logo.dot].fill), theme);

        // The slit cuts only the ring: a mask that is everything but the band along its axis.
        let (c, d, half) = plan.slit();
        let n = (-d.y, d.x);
        let len = 4.0 * plan.ro.max(logo.height());
        let corner = |s: f64, o: f64| ((c.x + s * d.x + o * n.0) as f32, (c.y + s * d.y + o * n.1) as f32);
        let mut mb = PathBuilder::new();
        if let Some(r) = Rect::from_xywh(fx as f32, fy as f32, fw as f32, fh as f32) {
            mb.push_rect(r);
        }
        let pts = [corner(-len, -half), corner(len, -half), corner(len, half), corner(-len, half)];
        mb.move_to(pts[0].0, pts[0].1);
        for p in &pts[1..] {
            mb.line_to(p.0, p.1);
        }
        mb.close();
        let mut cut = Mask::new(width, height).context("frame too large")?;
        if let Some(p) = mb.finish() {
            cut.fill_path(&p, FillRule::EvenOdd, true, tf);
        }

        for (i, sh) in logo.geo.shapes.iter().enumerate() {
            if i == logo.dot {
                continue;
            }
            let in_ring = logo.ring.contains(&i);
            if in_ring && plan.variant == Variant::Spin {
                continue;
            }
            if let Some(p) = shape_path(logo, i) {
                let mask = if in_ring { Some(&cut) } else { None };
                bg.fill_path(&p, &paint(themed(hex(&sh.fill), theme)), FillRule::Winding, tf, mask);
            }
        }
        if plan.variant == Variant::Spin {
            let mut b = PathBuilder::new();
            let rc = plan.ring_c;
            b.push_circle(rc.x as f32, rc.y as f32, plan.ro as f32);
            b.push_circle(rc.x as f32, rc.y as f32, plan.ri as f32);
            if let Some(p) = b.finish() {
                bg.fill_path(&p, &paint(ring_rgb), FillRule::EvenOdd, tf, Some(&cut));
            }
        }
        let dot_path = shape_path(logo, logo.dot).context("the dot has no outline")?;
        Ok(Self { logo, plan, width, height, tf, background: bg, dot_path, dot_rgb, ring_rgb })
    }

    fn draw_dot(&self, px: &mut Pixmap, s: &DotState) {
        if !s.visible {
            return;
        }
        let c = self.logo.dot_c;
        let tf = self
            .tf
            .pre_translate(s.x as f32, s.y as f32)
            .pre_rotate(s.rot as f32)
            .pre_scale(s.sx as f32, s.sy as f32)
            .pre_translate(-c.x as f32, -c.y as f32);
        let lerp = |a: [u8; 3], b: [u8; 3], t: f64| {
            let m = |i: usize| (a[i] as f64 + (b[i] as f64 - a[i] as f64) * t).round() as u8;
            [m(0), m(1), m(2)]
        };
        match self.plan.color {
            ColorMode::Blend => {
                px.fill_path(
                    &self.dot_path,
                    &paint(lerp(self.dot_rgb, self.ring_rgb, s.mix)),
                    FillRule::Winding,
                    tf,
                    None,
                );
            }
            ColorMode::Fill if s.mix > 0.0 => {
                px.fill_path(&self.dot_path, &paint(self.dot_rgb), FillRule::Winding, tf, None);
                // Ring colour on the side facing the wall, its edge moving across the dot.
                let r = self.logo.dot_r;
                let from = r * (1.0 - 2.0 * s.mix) - 0.002 * r;
                let mut mask = match Mask::new(self.width, self.height) {
                    Some(m) => m,
                    None => return,
                };
                if let Some(rect) = Rect::from_ltrb(from as f32, (-2.0 * r) as f32, (2.0 * r) as f32, (2.0 * r) as f32)
                {
                    let mtf = self.tf.pre_translate(s.x as f32, s.y as f32).pre_rotate(s.edge as f32);
                    mask.fill_path(&PathBuilder::from_rect(rect), FillRule::Winding, true, mtf);
                }
                px.fill_path(&self.dot_path, &paint(self.ring_rgb), FillRule::Winding, tf, Some(&mask));
            }
            _ => {
                px.fill_path(&self.dot_path, &paint(self.dot_rgb), FillRule::Winding, tf, None);
            }
        }
    }

    /// One frame from one or more sub-samples, averaged (motion blur).
    pub fn frame(&self, subs: &[DotState]) -> Result<Pixmap> {
        if subs.len() <= 1 {
            let mut px = self.background.clone();
            if let Some(s) = subs.first() {
                self.draw_dot(&mut px, s);
            }
            return Ok(px);
        }
        let mut acc = vec![0u32; (self.width * self.height * 4) as usize];
        for s in subs {
            let mut px = self.background.clone();
            self.draw_dot(&mut px, s);
            for (a, v) in acc.iter_mut().zip(px.data()) {
                *a += *v as u32;
            }
        }
        let mut out = Pixmap::new(self.width, self.height).context("frame too large")?;
        let n = subs.len() as u32;
        for (o, a) in out.data_mut().iter_mut().zip(&acc) {
            *o = ((a + n / 2) / n) as u8;
        }
        Ok(out)
    }
}

/// Frames side by side in a grid, for checking a motion at a glance.
pub fn contact_sheet(frames: &[Pixmap], cols: u32) -> Result<Pixmap> {
    let first = frames.first().context("no frames")?;
    let (w, h) = (first.width(), first.height());
    let rows = (frames.len() as u32).div_ceil(cols);
    let mut sheet = Pixmap::new(w * cols, h * rows).context("sheet too large")?;
    sheet.fill(Color::from_rgba8(200, 200, 200, 255));
    for (i, f) in frames.iter().enumerate() {
        let (x, y) = ((i as u32 % cols) * w, (i as u32 / cols) * h);
        sheet.draw_pixmap(x as i32, y as i32, f.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
    }
    Ok(sheet)
}
