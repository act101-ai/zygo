//! Derived values (K§6.2.4): cell, scores, bar, rollup and release state.

use crate::model::*;

/// The grade of a cell (K-D7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grade {
    Full,
    Partial,
    None,
    Na,
}

/// A criterion that is not met, or is `n/a`: the keys of a K§6.2.6 JSON `missing` entry.
#[derive(Debug, Clone, PartialEq)]
pub struct Unmet {
    pub criterion: String,
    pub text: String,
    pub reason: Option<String>,
}

/// A `met` criterion whose grade has a reason: the keys of a K§6.2.6 JSON `met_reasons` entry.
#[derive(Debug, Clone, PartialEq)]
pub struct MetReason {
    pub criterion: String,
    pub reason: String,
}

/// One cell of the matrix: a client's grade for one capability.
#[derive(Debug, Clone, PartialEq)]
pub struct Cell {
    pub grade: Grade,
    /// met ÷ applicable, for display only; `scores` never reads it.
    pub value: Option<f64>,
    pub missing: Vec<Unmet>,
    pub na: Vec<Unmet>,
}

/// Percent scores, each rounded down once from the exact fraction (K-D8); `None` is `n/a`.
#[derive(Debug, Clone, PartialEq)]
pub struct Scores {
    pub total: Option<u32>,
    pub core: Option<u32>,
    pub standard: Option<u32>,
    pub extra: Option<u32>,
}

/// The core bar (K-D9, K-D18).
#[derive(Debug, Clone, PartialEq)]
pub struct Bar {
    pub meets: bool,
    /// The ids of the core capabilities that fail the bar, in registry order.
    pub failing: Vec<String>,
    /// The criteria of the client's approved bar exceptions, in registry order.
    pub exceptions: Vec<String>,
}

/// The keys of a JSON rollup row.
#[derive(Debug, Clone, PartialEq)]
pub struct Counts {
    pub full: u32,
    pub partial: u32,
    pub none: u32,
    pub na: u32,
    pub met: u32,
    pub applicable: u32,
}

/// A client's rollup: counts per tier and in total, the bar and the release state.
#[derive(Debug, Clone, PartialEq)]
pub struct Rollup {
    pub core: Counts,
    pub standard: Counts,
    pub extra: Counts,
    pub total: Counts,
    pub bar: Bar,
    pub release: &'static str,
}

/// The cell of `capability` for `g`. Panics on an id not in `reg` (a caller bug).
pub fn cell(reg: &Registry, g: &GradeFile, capability: &str) -> Cell {
    let cap = capability_of(reg, capability);
    let (met, applicable) = counts(cap, g);
    let unmet = |c: &Criterion| Unmet { criterion: c.id.clone(), text: c.text.clone(), reason: grade_of(g, &c.id).and_then(|e| e.reason.clone()) };
    let status = |c: &Criterion| grade_of(g, &c.id).map(|e| e.status);
    let grade = match (met, applicable) {
        (_, 0) => Grade::Na,
        (m, a) if m == a => Grade::Full,
        (0, _) => Grade::None,
        _ => Grade::Partial,
    };
    Cell {
        grade,
        value: (applicable > 0).then(|| f64::from(met) / f64::from(applicable)),
        missing: cap.criterion.iter().filter(|c| !matches!(status(c), Some(Status::Met | Status::Na))).map(unmet).collect(),
        na: cap.criterion.iter().filter(|c| status(c) == Some(Status::Na)).map(unmet).collect(),
    }
}

/// The `met` criteria of `capability` whose grade has a reason, in registry order (K§6.2.6). A blank reason
/// (`blank`: absent or only white space) is no reason. Panics on an id not in `reg` (a caller bug).
pub fn met_reasons(reg: &Registry, g: &GradeFile, capability: &str) -> Vec<MetReason> {
    capability_of(reg, capability)
        .criterion
        .iter()
        .filter_map(|c| {
            let e = grade_of(g, &c.id).filter(|e| e.status == Status::Met && !blank(&e.reason))?;
            e.reason.clone().map(|reason| MetReason { criterion: c.id.clone(), reason })
        })
        .collect()
}

fn capability_of<'a>(reg: &'a Registry, id: &str) -> &'a Capability {
    reg.capability.iter().find(|c| c.id == id).unwrap_or_else(|| panic!("no capability `{id}` in the registry"))
}

/// The grade of a criterion, independent of the order of its entries: the first `met` entry when any is `met` (the
/// rule of check item 6), else the first `not-met` entry (its reason stays), else the first `n/a` entry; `None` when
/// it has no grade (counts as not met). Check item 2 faults a criterion graded twice.
fn grade_of<'a>(g: &'a GradeFile, criterion: &str) -> Option<&'a GradeEntry> {
    let entries = || g.grade.iter().filter(move |e| e.criterion == criterion);
    [Status::Met, Status::NotMet, Status::Na].into_iter().find_map(|s| entries().find(|e| e.status == s))
}

/// `(met, applicable)` of a capability: applicable = the criteria that are not `n/a`.
fn counts(cap: &Capability, g: &GradeFile) -> (u32, u32) {
    let status = |c: &Criterion| grade_of(g, &c.id).map(|e| e.status);
    let met = cap.criterion.iter().filter(|c| status(c) == Some(Status::Met)).count() as u32;
    let applicable = cap.criterion.iter().filter(|c| status(c) != Some(Status::Na)).count() as u32;
    (met, applicable)
}

/// The tier weights of the total score (K§6.2.4): core, standard, extra.
pub const WEIGHTS: [u32; 3] = [3, 2, 1];

/// The tier and total scores of `g`. Panics with `score fraction overflow` when an exact value or an intermediate
/// product (for example 100 × num in the percent) does not fit in `u128`, even when the exact result would fit:
/// it fails closed and never gives a wrong score.
pub fn scores(reg: &Registry, g: &GradeFile) -> Scores {
    let fits = |x: Option<Frac>| x.unwrap_or_else(|| overflow(g));
    let sum = |xs: Vec<Frac>| fits(xs.into_iter().try_fold(Frac::new(0, 1), Frac::add));
    let tier = |t: Tier| {
        let values: Vec<Frac> = reg
            .capability
            .iter()
            .filter(|c| c.tier == t)
            .map(|c| counts(c, g))
            .filter(|&(_, applicable)| applicable > 0)
            .map(|(met, applicable)| Frac::new(met.into(), applicable.into()))
            .collect();
        let n = values.len() as u128;
        (n > 0).then(|| fits(sum(values).div(n)))
    };
    let (core, standard, extra) = (tier(Tier::Core), tier(Tier::Standard), tier(Tier::Extra));
    let [wc, ws, we] = WEIGHTS.map(u128::from);
    let weighted = [(wc, core), (ws, standard), (we, extra)];
    let weights: u128 = weighted.iter().filter(|(_, s)| s.is_some()).map(|(w, _)| w).sum();
    let total = (weights > 0).then(|| {
        let terms = weighted.iter().filter_map(|&(w, s)| s.map(|s| fits(s.mul(w)))).collect();
        fits(sum(terms).div(weights))
    });
    let percent = |x: Option<Frac>| x.map(|x| x.percent().unwrap_or_else(|| overflow(g)) as u32);
    Scores { total: percent(total), core: percent(core), standard: percent(standard), extra: percent(extra) }
}

fn overflow(g: &GradeFile) -> ! {
    panic!("client `{}`: score fraction overflow", g.client)
}

/// An exact non-negative fraction `num / den` (den > 0), reduced by the gcd after each operation, so the rounding
/// is the last step (K§6.2.4). Each operation uses checked arithmetic and gives `None` on overflow.
#[derive(Debug, Clone, Copy)]
struct Frac {
    num: u128,
    den: u128,
}

impl Frac {
    fn new(num: u128, den: u128) -> Frac {
        let d = gcd(num, den);
        Frac { num: num / d, den: den / d }
    }

    fn add(self, o: Frac) -> Option<Frac> {
        let num = self.num.checked_mul(o.den)?.checked_add(o.num.checked_mul(self.den)?)?;
        Some(Frac::new(num, self.den.checked_mul(o.den)?))
    }

    fn mul(self, k: u128) -> Option<Frac> {
        Some(Frac::new(self.num.checked_mul(k)?, self.den))
    }

    fn div(self, k: u128) -> Option<Frac> {
        Some(Frac::new(self.num, self.den.checked_mul(k)?))
    }

    /// ⌊100 × x⌋.
    fn percent(self) -> Option<u128> {
        Some(self.num.checked_mul(100)? / self.den)
    }
}

fn gcd(a: u128, b: u128) -> u128 {
    if b == 0 {
        a.max(1)
    } else {
        gcd(b, a % b)
    }
}

/// The core bar of `g`.
pub fn bar(reg: &Registry, g: &GradeFile) -> Bar {
    let approved: Vec<&BarException> = reg.bar_exception.iter().filter(|b| b.client == g.client && !blank(&b.approved)).collect();
    let counts = |criterion: &str| match grade_of(g, criterion).map(|e| e.status) {
        Some(Status::Met) => true,
        Some(Status::NotMet) => approved.iter().any(|b| b.criterion == criterion),
        Some(Status::Na) | None => false,
    };
    let failing: Vec<String> = reg
        .capability
        .iter()
        .filter(|cap| cap.tier == Tier::Core && cap.criterion.iter().any(|c| !counts(&c.id)))
        .map(|cap| cap.id.clone())
        .collect();
    Bar { meets: failing.is_empty(), failing, exceptions: approved.iter().map(|b| b.criterion.clone()).collect() }
}

/// The rollup of `g`; `supported` is the client's flag.
pub fn rollup(reg: &Registry, g: &GradeFile, supported: bool) -> Rollup {
    let tier = |t: Tier| {
        let mut n = Counts { full: 0, partial: 0, none: 0, na: 0, met: 0, applicable: 0 };
        for cap in reg.capability.iter().filter(|c| c.tier == t) {
            match cell(reg, g, &cap.id).grade {
                Grade::Full => n.full += 1,
                Grade::Partial => n.partial += 1,
                Grade::None => n.none += 1,
                Grade::Na => n.na += 1,
            }
            let (met, applicable) = counts(cap, g);
            n.met += met;
            n.applicable += applicable;
        }
        n
    };
    let (core, standard, extra) = (tier(Tier::Core), tier(Tier::Standard), tier(Tier::Extra));
    let total = Counts {
        full: core.full + standard.full + extra.full,
        partial: core.partial + standard.partial + extra.partial,
        none: core.none + standard.none + extra.none,
        na: core.na + standard.na + extra.na,
        met: core.met + standard.met + extra.met,
        applicable: core.applicable + standard.applicable + extra.applicable,
    };
    let bar = bar(reg, g);
    let release = match (bar.meets, supported) {
        (false, _) => "below bar",
        (true, true) => "supported",
        (true, false) => "meets bar, not released",
    };
    Rollup { core, standard, extra, total, bar, release }
}
