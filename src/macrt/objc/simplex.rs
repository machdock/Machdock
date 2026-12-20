//! Linear constraint solver (the Cassowary method) for Auto Layout: required rules must hold,
//! the others are met as well as possible by weight.

use std::collections::BTreeMap;

const EPS: f64 = 1e-8;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Kind {
    Outside,
    Slack,
    Error,
    Dummy,
}
type Sym = (u32, Kind);

#[derive(Clone, Default, Debug)]
struct Row {
    c: f64,
    cells: BTreeMap<Sym, f64>,
}
impl Row {
    fn add(&mut self, s: Sym, k: f64) {
        let v = self.cells.entry(s).or_insert(0.0);
        *v += k;
        if v.abs() < EPS {
            self.cells.remove(&s);
        }
    }
    fn add_row(&mut self, r: &Row, k: f64) {
        self.c += r.c * k;
        for (s, v) in &r.cells {
            self.add(*s, v * k);
        }
    }
    /// 0 = row  →  s = row
    fn solve_for(&mut self, s: Sym) {
        let k = -1.0 / self.cells.remove(&s).unwrap_or(1.0);
        self.c *= k;
        self.cells.values_mut().for_each(|v| *v *= k);
    }
    fn solve_for2(&mut self, left: Sym, right: Sym) {
        self.add(left, -1.0);
        self.solve_for(right);
    }
    fn substitute(&mut self, s: Sym, r: &Row) {
        if let Some(k) = self.cells.remove(&s) {
            self.add_row(r, k);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Rel {
    Le,
    Eq,
    Ge,
}
/// Weight of rules that must hold.
pub const REQUIRED: f64 = f64::INFINITY;

#[derive(Default)]
pub struct Solver {
    rows: BTreeMap<Sym, Row>,
    goal: Row,
    artificial: Option<Row>,
    next: u32,
    vars: Vec<Sym>,
}
impl Solver {
    pub fn var(&mut self) -> usize {
        let s = self.sym(Kind::Outside);
        self.vars.push(s);
        self.vars.len() - 1
    }
    fn sym(&mut self, k: Kind) -> Sym {
        self.next += 1;
        (self.next, k)
    }
    /// Adds `terms + c (rel) 0`; false if a required rule contradicts the ones before (it is left out then).
    pub fn add(&mut self, terms: &[(usize, f64)], c: f64, rel: Rel, weight: f64) -> bool {
        let mut row = Row { c, ..Default::default() };
        for &(v, k) in terms {
            let s = self.vars[v];
            match self.rows.get(&s) {
                Some(r) => row.add_row(&r.clone(), k),
                None => row.add(s, k),
            }
        }
        let required = weight == REQUIRED;
        let (marker, mut other) = match rel {
            Rel::Eq if required => (self.sym(Kind::Dummy), None),
            Rel::Eq => {
                let (p, m) = (self.sym(Kind::Error), self.sym(Kind::Error));
                row.add(p, -1.0);
                row.add(m, 1.0);
                self.goal.add(p, weight);
                self.goal.add(m, weight);
                (p, Some(m))
            }
            _ => {
                let k = if rel == Rel::Le { 1.0 } else { -1.0 };
                let s = self.sym(Kind::Slack);
                row.add(s, k);
                let mut o = None;
                if !required {
                    let e = self.sym(Kind::Error);
                    row.add(e, -k);
                    self.goal.add(e, weight);
                    o = Some(e);
                }
                (s, o)
            }
        };
        if marker.1 == Kind::Dummy {
            row.add(marker, 1.0);
            other = None;
        }
        if row.c < 0.0 {
            row.c = -row.c;
            row.cells.values_mut().for_each(|v| *v = -*v);
        }
        let usable = |s: Sym| matches!(s.1, Kind::Slack | Kind::Error) && row.cells.get(&s).is_some_and(|k| *k < 0.0);
        let subject = row.cells.keys().find(|s| s.1 == Kind::Outside).copied().or_else(|| Some(marker).filter(|s| usable(*s))).or_else(|| other.filter(|s| usable(*s)));
        let subject = match subject {
            Some(s) => s,
            None if row.cells.keys().all(|s| s.1 == Kind::Dummy) => {
                if row.c.abs() > 1e-6 {
                    return false;
                }
                marker
            }
            None => return self.add_artificial(row),
        };
        row.solve_for(subject);
        self.replace(subject, &row);
        self.rows.insert(subject, row);
        true
    }
    fn replace(&mut self, s: Sym, r: &Row) {
        for x in self.rows.values_mut() {
            x.substitute(s, r);
        }
        self.goal.substitute(s, r);
        if let Some(a) = &mut self.artificial {
            a.substitute(s, r);
        }
    }
    fn add_artificial(&mut self, row: Row) -> bool {
        let art = self.sym(Kind::Slack);
        self.rows.insert(art, row.clone());
        self.artificial = Some(row);
        self.optimize(true);
        let ok = self.artificial.take().is_some_and(|a| a.c.abs() < 1e-6);
        if let Some(mut r) = self.rows.remove(&art)
            && ok
            && !r.cells.is_empty()
        {
            let Some(s) = r.cells.keys().find(|s| matches!(s.1, Kind::Slack | Kind::Error)).copied() else { return false };
            r.solve_for2(art, s);
            self.replace(s, &r);
            self.rows.insert(s, r);
        }
        for r in self.rows.values_mut() {
            r.cells.remove(&art);
        }
        self.goal.cells.remove(&art);
        ok
    }
    fn optimize(&mut self, artificial: bool) {
        for _ in 0..20_000 {
            let goal = if artificial { self.artificial.as_ref() } else { Some(&self.goal) };
            let Some(enter) = goal.and_then(|g| g.cells.iter().find(|(s, k)| s.1 != Kind::Dummy && **k < -1e-7).map(|(s, _)| *s)) else { return };
            let mut best: Option<(f64, Sym)> = None;
            for (s, r) in &self.rows {
                if s.1 == Kind::Outside {
                    continue;
                }
                if let Some(k) = r.cells.get(&enter).filter(|k| **k < 0.0) {
                    let q = -r.c / k;
                    if best.is_none_or(|b| q < b.0) {
                        best = Some((q, *s));
                    }
                }
            }
            let Some((_, leave)) = best else { return };
            let mut r = self.rows.remove(&leave).unwrap_or_default();
            r.solve_for2(leave, enter);
            self.replace(enter, &r);
            self.rows.insert(enter, r);
        }
    }
    pub fn solve(&mut self) {
        self.optimize(false);
    }
    pub fn value(&self, v: usize) -> f64 {
        self.rows.get(&self.vars[v]).map_or(0.0, |r| r.c)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strong_rules_win_and_contradictions_are_left_out() {
        let mut s = Solver::default();
        let (x, w, y, z) = (s.var(), s.var(), s.var(), s.var());
        // x = 10, x + w <= 100, y = x + w + 8, y + z = 200
        assert!(s.add(&[(x, 1.0)], -10.0, Rel::Eq, REQUIRED));
        assert!(s.add(&[(x, 1.0), (w, 1.0)], -100.0, Rel::Le, REQUIRED));
        assert!(s.add(&[(y, 1.0), (x, -1.0), (w, -1.0)], -8.0, Rel::Eq, REQUIRED));
        assert!(s.add(&[(y, 1.0), (z, 1.0)], -200.0, Rel::Eq, REQUIRED));
        // both want to be 50 wide, z more strongly; together they would need 100 of 182
        assert!(s.add(&[(w, 1.0)], -50.0, Rel::Eq, 10.0));
        assert!(s.add(&[(z, 1.0)], -50.0, Rel::Eq, 100.0));
        assert!(!s.add(&[(x, 1.0)], -11.0, Rel::Eq, REQUIRED));
        s.solve();
        assert!((s.value(x) - 10.0).abs() < 1e-6);
        assert!((s.value(w) - 90.0).abs() < 1e-6, "{}", s.value(w));
        assert!((s.value(y) - 108.0).abs() < 1e-6);
        assert!((s.value(z) - 92.0).abs() < 1e-6);
    }

    #[test]
    fn many_views_in_a_row() {
        let mut s = Solver::default();
        let v: Vec<(usize, usize)> = (0..150).map(|_| (s.var(), s.var())).collect();
        s.add(&[(v[0].0, 1.0)], 0.0, Rel::Eq, REQUIRED);
        for p in v.windows(2) {
            s.add(&[(p[1].0, 1.0), (p[0].0, -1.0), (p[0].1, -1.0)], -8.0, Rel::Eq, REQUIRED);
        }
        for p in &v {
            s.add(&[(p.1, 1.0)], 0.0, Rel::Ge, REQUIRED);
            s.add(&[(p.1, 1.0)], -20.0, Rel::Eq, 5.0);
        }
        s.solve();
        assert!((s.value(v[149].0) - 149.0 * 28.0).abs() < 1e-3);
    }
}
