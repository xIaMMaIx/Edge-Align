//! คณิตศาสตร์ล้วน ๆ ของการข้ามจอ ไม่เรียก Win32 จึงทดสอบได้ทุกการวางจอ
//!
//! พิกัดทุกค่าเป็นพิกเซลจริงบน virtual desktop ของ Windows
//! "along" คือแกนที่ขนานกับขอบร่วม, "perp" คือแกนที่ตั้งฉากกับขอบร่วม

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub l: i32,
    pub t: i32,
    pub r: i32,
    pub b: i32,
}

impl Rect {
    pub fn w(&self) -> i32 {
        self.r - self.l
    }
    pub fn h(&self) -> i32 {
        self.b - self.t
    }
    pub fn contains(&self, p: (i32, i32)) -> bool {
        p.0 >= self.l && p.0 < self.r && p.1 >= self.t && p.1 < self.b
    }
    /// ช่วงตามแนวขอบร่วม
    pub fn along(&self, side_by_side: bool) -> (f64, f64) {
        if side_by_side {
            (self.t as f64, self.b as f64)
        } else {
            (self.l as f64, self.r as f64)
        }
    }
    /// ช่วงตามแนวตั้งฉากกับขอบร่วม
    fn perp(&self, side_by_side: bool) -> (i32, i32) {
        if side_by_side {
            (self.l, self.r)
        } else {
            (self.t, self.b)
        }
    }
}

#[derive(Clone, Debug)]
pub struct Mon {
    pub id: String,
    pub name: String,
    pub r: Rect,
    /// ขนาดจริงเป็นมิลลิเมตร (หมุนตามทิศจอแล้ว)
    pub mm: Option<(f64, f64)>,
    pub dpi: u32,
    pub primary: bool,
}

/// ขอบร่วมหนึ่งคู่ `a` คือจอซ้าย (หรือบน), `b` คือจอขวา (หรือล่าง)
/// จุด pa[i] บนจอ a อยู่ระดับเดียวกับ pb[i] บนจอ b ที่เหลือเป็นเส้นตรงผ่านสองจุดนี้
#[derive(Clone, Debug)]
pub struct Link {
    pub a: usize,
    pub b: usize,
    pub side_by_side: bool,
    pub pa: [f64; 2],
    pub pb: [f64; 2],
    pub tuned: bool,
}

pub fn lerp_map(from: [f64; 2], to: [f64; 2], p: f64) -> f64 {
    to[0] + (p - from[0]) * (to[1] - to[0]) / (from[1] - from[0])
}

impl Link {
    pub fn mon(&self, side: usize) -> usize {
        [self.a, self.b][side]
    }
    /// แปลงตำแหน่งจากฝั่ง `from` (0 = a, 1 = b) ไปอีกฝั่ง
    pub fn map(&self, from: usize, p: f64) -> f64 {
        if from == 0 {
            lerp_map(self.pa, self.pb, p)
        } else {
            lerp_map(self.pb, self.pa, p)
        }
    }
    /// ขยับหมุดเข้าด้านในให้จับง่าย โดยเส้นแปลงยังเป็นเส้นเดิม
    pub fn inset(&mut self, mons: &[Mon]) {
        let (alo, ahi) = mons[self.a].r.along(self.side_by_side);
        let (blo, bhi) = mons[self.b].r.along(self.side_by_side);
        let lo = alo.max(self.map(1, blo));
        let hi = ahi.min(self.map(1, bhi));
        if hi - lo < 2.0 {
            return;
        }
        let pa = [lo + (hi - lo) * 0.15, lo + (hi - lo) * 0.85];
        let pb = [self.map(0, pa[0]), self.map(0, pa[1])];
        self.pa = pa;
        self.pb = pb;
    }
}

/// ขีดไม้บรรทัด: ลำดับขีด และตำแหน่งบนจอ a กับจอ b ที่ควรอยู่ระดับเดียวกัน
/// ระยะห่าง 1 ซม. จริง ถ้าไม่รู้ขนาดจอใช้ทุก 50 px
pub fn ruler(mons: &[Mon], l: &Link) -> Vec<(i32, [f64; 2])> {
    let (a, b) = (&mons[l.a], &mons[l.b]);
    let (alo, ahi) = a.r.along(l.side_by_side);
    let (blo, bhi) = b.r.along(l.side_by_side);
    let step = a.mm.map_or(50.0, |mm| (ahi - alo) / if l.side_by_side { mm.1 } else { mm.0 } * 10.0);
    let (lo, hi) = (alo.min(l.map(1, blo)), ahi.max(l.map(1, bhi)));
    let n = ((hi - lo) / step).min(2000.0) as i32;
    (0..=n).map(|i| (i, lo + i as f64 * step)).map(|(i, p)| (i, [p, l.map(0, p)])).collect()
}

/// หาขอบร่วมทั้งหมดและคำนวณตำแหน่งเริ่มต้นจากขนาดจริงของจอ
pub fn auto_links(mons: &[Mon]) -> Vec<Link> {
    let mut out = Vec::new();
    for sbs in [true, false] {
        let mut pairs = Vec::new();
        for i in 0..mons.len() {
            for j in 0..mons.len() {
                if i == j || (mons[i].r.perp(sbs).1 - mons[j].r.perp(sbs).0).abs() > 1 {
                    continue;
                }
                let (a, b) = (mons[i].r.along(sbs), mons[j].r.along(sbs));
                if a.1.min(b.1) - a.0.max(b.0) > 0.0 {
                    pairs.push((i, j));
                }
            }
        }
        // รวมจอที่แตะขอบเส้นเดียวกันต่อเนื่องเป็นกลุ่มเดียว
        while let Some(first) = pairs.pop() {
            let mut group = vec![first];
            loop {
                let before = group.len();
                pairs.retain(|p| {
                    let joined = group.iter().any(|g| g.0 == p.0 || g.1 == p.1);
                    if joined {
                        group.push(*p);
                    }
                    !joined
                });
                if group.len() == before {
                    break;
                }
            }
            let uniq = |it: &mut dyn Iterator<Item = usize>| {
                let mut v: Vec<usize> = it.collect();
                v.sort_by_key(|&i| mons[i].r.along(sbs).0 as i64);
                v.dedup();
                v
            };
            let ls = uniq(&mut group.iter().map(|g| g.0));
            let rs = uniq(&mut group.iter().map(|g| g.1));
            link_group(mons, sbs, &ls, &rs, &mut out);
        }
    }
    out.sort_by_key(|l| (l.a, l.b, l.side_by_side));
    out
}

/// วางจอสองฝั่งของขอบลงบน "แกนกลาง" เดียวกัน แล้วเชื่อมจอที่ช่วงซ้อนกัน
fn link_group(mons: &[Mon], sbs: bool, ls: &[usize], rs: &[usize], out: &mut Vec<Link>) {
    if let Some(s) = physical_spans(mons, sbs, ls, rs) {
        let v = overlaps(mons, sbs, ls, rs, &s);
        // ทุกจอต้องมีทางข้ามและจูนได้ ถ้าขนาดจริงทำให้จอไหนหลุดออกไปให้ใช้ตำแหน่งใน Windows
        if ls.iter().all(|&i| v.iter().any(|l| l.a == i)) && rs.iter().all(|&i| v.iter().any(|l| l.b == i)) {
            out.extend(v);
            return;
        }
    }
    let px = |v: &[usize]| v.iter().map(|&i| mons[i].r.along(sbs)).collect();
    out.extend(overlaps(mons, sbs, ls, rs, &(px(ls), px(rs))));
}

fn overlaps(mons: &[Mon], sbs: bool, ls: &[usize], rs: &[usize], (cl, cr): &Spans) -> Vec<Link> {
    let mut out = Vec::new();
    for (x, &a) in ls.iter().enumerate() {
        for (y, &b) in rs.iter().enumerate() {
            let (ca, cb) = (cl[x], cr[y]);
            let (lo, hi) = (ca.0.max(cb.0), ca.1.min(cb.1));
            if hi - lo <= 1e-6 * (ca.1 - ca.0) {
                continue;
            }
            let back = |c: (f64, f64), i: usize| {
                let p = mons[i].r.along(sbs);
                [lo, hi].map(|v| lerp_map([c.0, c.1], [p.0, p.1], v))
            };
            let (pa, pb) = (back(ca, a), back(cb, b));
            // ช่วงซ้อนเล็กกว่า 1 พิกเซลเป็นแค่เศษปัดเลข
            if pa[1] - pa[0] >= 1.0 && pb[1] - pb[0] >= 1.0 {
                out.push(Link { a, b, side_by_side: sbs, pa, pb, tuned: false });
            }
        }
    }
    out
}

type Spans = (Vec<(f64, f64)>, Vec<(f64, f64)>);

/// ใช้ขนาดมิลลิเมตรจริง คืน None ถ้ามีจอที่ไม่รู้ขนาด
fn physical_spans(mons: &[Mon], sbs: bool, ls: &[usize], rs: &[usize]) -> Option<Spans> {
    let span = |v: &[usize]| {
        v.iter().map(|&i| mons[i].r.along(sbs)).fold((f64::MAX, f64::MIN), |s, p| (s.0.min(p.0), s.1.max(p.1)))
    };
    let (sl, sr) = (span(ls), span(rs));
    let stack = |v: &[usize]| -> Option<Vec<(f64, f64)>> {
        let mut at = 0.0;
        v.iter()
            .map(|&i| {
                let mm = mons[i].mm?;
                let len = if sbs { mm.1 } else { mm.0 };
                at += len;
                Some((at - len, at))
            })
            .collect()
    };
    let (cl, mut cr) = (stack(ls)?, stack(rs)?);
    let (ml, mr) = (cl.last()?.1, cr.last()?.1);
    let (len_l, len_r) = (sl.1 - sl.0, sr.1 - sr.0);
    let tol = 0.02 * len_l.min(len_r);
    let top = (sl.0 - sr.0).abs() <= tol;
    let bot = (sl.1 - sr.1).abs() <= tol;
    let off = match (top, bot) {
        (true, false) => 0.0,
        (false, true) => ml - mr,
        // ไม่ชิดขอบไหน: ให้กึ่งกลางของช่วงที่ซ้อนกันใน Windows ตรงกันบนจอจริง
        _ => {
            let mid = (sl.0.max(sr.0) + sl.1.min(sr.1)) / 2.0;
            (mid - sl.0) / len_l * ml - (mid - sr.0) / len_r * mr
        }
    };
    for c in &mut cr {
        c.0 += off;
        c.1 += off;
    }
    Some((cl, cr))
}

/// ตัวตัดสินว่าเมาส์ควรไปโผล่ที่ไหน ใช้ใน hook จึงต้องเร็วและไม่จองหน่วยความจำ
pub struct Engine {
    pub rects: Vec<Rect>,
    pub links: Vec<Link>,
}

impl Engine {
    pub fn new(mons: &[Mon], links: &[Link]) -> Self {
        Self { rects: mons.iter().map(|m| m.r).collect(), links: links.to_vec() }
    }

    pub fn bounds(&self) -> Rect {
        self.rects.iter().fold(Rect { l: i32::MAX, t: i32::MAX, r: i32::MIN, b: i32::MIN }, |s, r| Rect {
            l: s.l.min(r.l),
            t: s.t.min(r.t),
            r: s.r.max(r.r),
            b: s.b.max(r.b),
        })
    }

    /// คืนตำแหน่งใหม่เมื่อเมาส์ข้ามขอบที่มีจอเชื่อมอยู่ คืน None = ปล่อยให้ Windows จัดการ
    pub fn step(&self, prev: (i32, i32), pt: (i32, i32)) -> Option<(i32, i32)> {
        let cur = self.rects.iter().position(|r| r.contains(prev))?;
        let r = self.rects[cur];
        if r.contains(pt) {
            return None;
        }
        // ข้ามขอบซ้าย/ขวา และบน/ล่าง ที่เวลาเท่าไรของการเคลื่อนครั้งนี้ (0..1)
        let hit = |sbs: bool| -> Option<(f64, bool, bool)> {
            let (lo, hi) = r.perp(sbs);
            let (p, q) = if sbs { (prev.0, pt.0) } else { (prev.1, pt.1) };
            let edge = if q >= hi {
                hi
            } else if q < lo {
                lo
            } else {
                return None;
            };
            Some(((edge as f64 - (p as f64 + 0.5)) / (q - p) as f64, sbs, q >= hi))
        };
        let (h, v) = (hit(true), hit(false));
        let order = match (h, v) {
            (Some(a), Some(b)) if b.0 < a.0 => [v, h],
            _ => [h, v],
        };
        order.into_iter().flatten().find_map(|(t, sbs, forward)| self.cross(cur, prev, pt, t, sbs, forward))
    }

    fn cross(&self, cur: usize, prev: (i32, i32), pt: (i32, i32), t: f64, sbs: bool, forward: bool) -> Option<(i32, i32)> {
        let from = if forward { 0 } else { 1 };
        let r = self.rects[cur];
        let (p, q) = if sbs { (prev.1, pt.1) } else { (prev.0, pt.0) };
        let (lo, hi) = r.along(sbs);
        let at = (p as f64 + 0.5 + (q - p) as f64 * t).clamp(lo + 0.5, hi - 0.5);

        // มีหลายจอที่ขอบเดียวกัน: เลือกจอที่ตำแหน่งแปลงแล้วตกอยู่ในจอ ไม่มีก็เอาจอที่ใกล้สุด
        let mut best: Option<(f64, usize, f64, f64)> = None;
        for l in self.links.iter().filter(|l| l.side_by_side == sbs && l.mon(from) == cur) {
            let to = l.mon(1 - from);
            let m = l.map(from, at);
            let (tlo, thi) = self.rects[to].along(sbs);
            let miss = (tlo - m).max(m - thi).max(0.0) / (thi - tlo);
            if best.is_none_or(|b| miss < b.0) {
                let scale = (l.map(from, at + 1.0) - m).abs();
                best = Some((miss, to, m, scale));
            }
        }
        let (_, to, m, scale) = best?;
        let d = self.rects[to];
        let (tlo, thi) = d.along(sbs);
        let along = m + (q - p) as f64 * (1.0 - t) * scale;
        let along = (along.floor() as i32).clamp(tlo as i32, thi as i32 - 1);
        let over = if sbs { pt.0 } else { pt.1 };
        let (plo, phi) = d.perp(sbs);
        let perp = if forward { plo + over - r.perp(sbs).1 } else { phi + over - r.perp(sbs).0 };
        let perp = perp.clamp(plo, phi - 1);
        Some(if sbs { (perp, along) } else { (along, perp) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(l: i32, t: i32, w: i32, h: i32) -> Mon {
        Mon {
            id: format!("{l},{t}"),
            name: String::new(),
            r: Rect { l, t, r: l + w, b: t + h },
            mm: None,
            dpi: 96,
            primary: false,
        }
    }
    fn eng(mons: &[Mon]) -> Engine {
        Engine::new(mons, &auto_links(mons))
    }

    /// จอพร้อมขนาดจริงเป็นมิลลิเมตร
    fn mm(l: i32, t: i32, w: i32, h: i32, a: f64, b: f64) -> Mon {
        Mon { mm: Some((a, b)), ..m(l, t, w, h) }
    }

    #[test]
    fn same_physical_size_edges_meet() {
        // ขนาดจริงเท่ากัน ความละเอียดต่างกัน: ปลายขอบตรงกันพอดี
        let e = eng(&[mm(0, 0, 3840, 2160, 597., 336.), mm(3840, 0, 1920, 1080, 597., 336.)]);
        assert_eq!(e.step((3839, 0), (3840, 0)), Some((3840, 0)));
        assert_eq!(e.step((3839, 2159), (3840, 2159)), Some((3840, 1079)));
        assert_eq!(e.step((3840, 540), (3830, 540)), Some((3830, 1081)));
    }

    #[test]
    fn stacked_and_negative_coordinates() {
        // ชิดซ้าย จอบนกว้างจริงเท่าจอล่าง
        let e = eng(&[mm(-300, -1440, 2560, 1440, 600., 340.), mm(-300, 0, 1920, 1080, 600., 340.)]);
        assert_eq!(e.step((-300, -1), (-300, 2)), Some((-300, 2)));
        assert_eq!(e.step((2259, -1), (2259, 0)), Some((1619, 0)));
    }

    #[test]
    fn unknown_size_keeps_windows_position() {
        // ไม่รู้ขนาดจริง: ห้ามเดาจากความละเอียด ใช้ตำแหน่งที่จัดไว้ใน Windows
        let e = eng(&[m(0, 0, 3840, 2160), mm(3840, 0, 1920, 1080, 531., 299.)]);
        assert_eq!(e.step((3839, 700), (3840, 700)), Some((3840, 700)));
        // เลยปลายจอเล็ก: ไม่ติด ไปปลายที่ใกล้สุด
        assert_eq!(e.step((3839, 2000), (3840, 2000)), Some((3840, 1079)));
    }

    #[test]
    fn every_monitor_stays_reachable() {
        // ขนาดจริงทำให้จอล่างขวาหลุดจากขอบจอซ้าย ต้องถอยไปใช้ตำแหน่งใน Windows
        let mons = [mm(0, 0, 3840, 2160, 300., 170.), mm(3840, 0, 1920, 1080, 600., 340.), mm(3840, 1080, 1920, 1000, 600., 340.)];
        let l = auto_links(&mons);
        assert!(l.iter().any(|l| (l.a, l.b) == (0, 2)));
        assert_eq!(eng(&mons).step((3839, 1500), (3840, 1500)), Some((3840, 1500)));
    }

    #[test]
    fn ruler_marks_agree_on_both_monitors() {
        let mons = [mm(0, 0, 3840, 2160, 597., 336.), mm(3840, 1080, 1920, 1080, 531., 299.)];
        let l = auto_links(&mons).remove(0);
        let v = ruler(&mons, &l);
        assert_eq!(v.len(), 34);
        for w in v.windows(2) {
            // 1 ซม. เท่ากันจริงบนทั้งสองจอ
            assert!((w[1].1[0] - w[0].1[0] - 2160. / 33.6).abs() < 1e-6);
            assert!((w[1].1[1] - w[0].1[1] - 1080. / 29.9).abs() < 1e-6);
        }
    }

    #[test]
    fn diagonal_and_fast_moves_stay_on_a_monitor() {
        let mons = [m(0, 0, 3440, 1440), m(3440, -101, 1080, 1920), m(-1280, 200, 1280, 1024), m(500, -1080, 1920, 1080)];
        let e = eng(&mons);
        for (i, a) in mons.iter().enumerate() {
            for k in 0..4000i32 {
                let p = (a.r.l + (k * 37) % a.r.w(), a.r.t + (k * 91) % a.r.h());
                let q = (p.0 + (k * 7919) % 6000 - 3000, p.1 + (k * 104729) % 6000 - 3000);
                if let Some(n) = e.step(p, q) {
                    let to = mons.iter().position(|m| m.r.contains(n));
                    assert!(to.is_some_and(|t| t != i), "{p:?}->{q:?} = {n:?}");
                }
            }
        }
    }

    #[test]
    fn slides_along_free_edge_into_neighbour() {
        // ลากเฉียงขึ้นชนขอบบนที่ไม่มีจอ แต่ยังไปทางขวา: ต้องข้ามที่มุมบน
        let e = eng(&[m(0, 0, 3840, 2160), m(3840, 0, 1920, 1080)]);
        assert_eq!(e.step((3835, 1), (3845, -20)), Some((3845, 0)));
        assert_eq!(e.step((100, 0), (100, -5)), None);
    }

    #[test]
    fn crossing_uses_mm() {
        // 4K 27" สูง 336 มม. ข้าง 1080p 24" สูง 299 มม. ชิดล่าง
        let mut a = m(0, 0, 3840, 2160);
        let mut b = m(3840, 1080, 1920, 1080);
        a.mm = Some((597.0, 336.0));
        b.mm = Some((531.0, 299.0));
        let mons = [a, b];
        let e = Engine::new(&mons, &auto_links(&mons));
        assert_eq!(e.step((3839, 2159), (3840, 2159)).unwrap().1, 2159);
        // สูงจากล่าง 100 มม. = 643px บน 4K = 361px บน 1080p
        let y = e.step((3839, 2160 - 643), (3840, 2160 - 643)).unwrap().1;
        assert!((y - (2160 - 361)).abs() <= 1, "{y}");
        // เหนือขอบบนของจอเล็ก: ไปมุมที่ใกล้สุด ไม่ติด
        assert_eq!(e.step((3839, 0), (3840, 0)).unwrap().1, 1080);
    }

    #[test]
    fn inset_keeps_mapping() {
        let mons = [m(0, 0, 3440, 1440), m(3440, -101, 1080, 1920)];
        let mut l = auto_links(&mons).remove(0);
        let before = [0.0, 700.0, 1439.0].map(|p| l.map(0, p));
        l.inset(&mons);
        for (p, b) in [0.0, 700.0, 1439.0].into_iter().zip(before) {
            assert!((l.map(0, p) - b).abs() < 1e-6 && (l.map(1, b) - p).abs() < 1e-6);
        }
    }

    #[test]
    fn two_point_tuning_hits_both_points() {
        let mons = [m(0, 0, 3440, 1440), m(3440, -101, 1080, 1920)];
        let mut l = auto_links(&mons).remove(0);
        l.pa = [200.5, 1200.5];
        l.pb = [350.5, 1400.5];
        let e = Engine::new(&mons, &[l]);
        assert_eq!(e.step((3439, 200), (3440, 200)), Some((3440, 350)));
        assert_eq!(e.step((3439, 1200), (3440, 1200)), Some((3440, 1400)));
        assert_eq!(e.step((3440, 1400), (3439, 1400)), Some((3439, 1200)));
    }
}
