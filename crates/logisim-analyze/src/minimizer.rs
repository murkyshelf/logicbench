use crate::model::{Entry, Expression, OutputFormat, TruthTable};
use std::collections::{BTreeSet, HashSet};

/// Prime implicant with `unknowns` (don't-care bitmask) and `values` bitmask.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Implicant {
    pub unknowns: usize,
    pub values: usize,
}

impl Implicant {
    pub fn covers(&self, row: usize) -> bool {
        (row & !self.unknowns) == (self.values & !self.unknowns)
    }

    pub fn unknown_count(&self) -> u32 {
        self.unknowns.count_ones()
    }

    pub fn to_expression(&self, vars: &[String], format: OutputFormat) -> Expression {
        let n = vars.len();
        if n == 0 {
            return Expression::Constant(format == OutputFormat::SumOfProducts);
        }
        let mut literals = Vec::new();
        for (col, name) in vars.iter().enumerate() {
            let bit = 1usize << (n - 1 - col);
            if (self.unknowns & bit) != 0 {
                continue;
            }
            let is_one = (self.values & bit) != 0;
            let lit = match format {
                OutputFormat::SumOfProducts => {
                    if is_one {
                        Expression::Variable(name.clone())
                    } else {
                        Expression::Not(Box::new(Expression::Variable(name.clone())))
                    }
                }
                OutputFormat::ProductOfSums => {
                    if is_one {
                        Expression::Not(Box::new(Expression::Variable(name.clone())))
                    } else {
                        Expression::Variable(name.clone())
                    }
                }
            };
            literals.push(lit);
        }
        if literals.is_empty() {
            return Expression::Constant(format == OutputFormat::SumOfProducts);
        }
        if literals.len() == 1 {
            return literals.into_iter().next().unwrap();
        }
        match format {
            OutputFormat::SumOfProducts => Expression::And(literals),
            OutputFormat::ProductOfSums => Expression::Or(literals),
        }
    }
}

/// Quine-McCluskey + Petrick's Method minimizer matching `com.cburch.logisim.analyze.model.Implicant`.
pub fn compute_minimal(
    table: &TruthTable,
    col: usize,
    vars: &[String],
    format: OutputFormat,
) -> Expression {
    let n = vars.len();
    let row_count = 1usize << n;
    let target = match format {
        OutputFormat::SumOfProducts => Entry::One,
        OutputFormat::ProductOfSums => Entry::Zero,
    };

    let mut minterms = Vec::new();
    let mut initial = Vec::new();
    for r in 0..row_count {
        let e = table.get(r, col);
        if e == target {
            minterms.push(r);
            initial.push(Implicant {
                unknowns: 0,
                values: r,
            });
        } else if e == Entry::DontCare {
            initial.push(Implicant {
                unknowns: 0,
                values: r,
            });
        }
    }

    if minterms.is_empty() {
        return Expression::Constant(format == OutputFormat::ProductOfSums);
    }
    if initial.len() == row_count {
        return Expression::Constant(format == OutputFormat::SumOfProducts);
    }

    // 1. Group and merge implicants by Hamming weight
    let mut current: HashSet<Implicant> = initial.into_iter().collect();
    let mut primes = Vec::<Implicant>::new();

    loop {
        let mut by_weight: Vec<Vec<Implicant>> = vec![Vec::new(); n + 1];
        for &imp in &current {
            let w = (imp.values & !imp.unknowns).count_ones() as usize;
            by_weight[w].push(imp);
        }
        let mut next = HashSet::<Implicant>::new();
        let mut merged = HashSet::<Implicant>::new();

        for w in 0..n {
            for &a in &by_weight[w] {
                for &b in &by_weight[w + 1] {
                    if a.unknowns == b.unknowns {
                        let diff = (a.values ^ b.values) & !a.unknowns;
                        if diff.count_ones() == 1 {
                            merged.insert(a);
                            merged.insert(b);
                            next.insert(Implicant {
                                unknowns: a.unknowns | diff,
                                values: a.values & !diff,
                            });
                        }
                    }
                }
            }
        }

        for imp in &current {
            if !merged.contains(imp) {
                // Only keep primes covering at least one required minterm
                if minterms.iter().any(|&m| imp.covers(m)) && !primes.contains(imp) {
                    primes.push(*imp);
                }
            }
        }

        if next.is_empty() {
            break;
        }
        current = next;
    }

    // 2. Prime implicant chart: essential prime extraction + row/col dominance reduction
    let mut uncovered: BTreeSet<usize> = minterms.iter().copied().collect();
    let mut remaining_primes: Vec<usize> = (0..primes.len()).collect();
    let mut chosen = Vec::<Implicant>::new();

    loop {
        if uncovered.is_empty() {
            break;
        }
        let mut changed = false;

        // Essential primes: minterm covered by exactly 1 remaining prime
        let mut essential = HashSet::new();
        for &m in &uncovered {
            let mut covering = remaining_primes.iter().copied().filter(|&pi| primes[pi].covers(m));
            if let Some(first) = covering.next() {
                if covering.next().is_none() {
                    essential.insert(first);
                }
            }
        }

        if !essential.is_empty() {
            for &pi in &essential {
                chosen.push(primes[pi]);
                uncovered.retain(|&m| !primes[pi].covers(m));
            }
            remaining_primes.retain(|pi| !essential.contains(pi));
            changed = true;
        }

        // Remove primes covering no uncovered minterms, and dominated primes
        let before_len = remaining_primes.len();
        let covs: Vec<(usize, HashSet<usize>)> = remaining_primes
            .iter()
            .map(|&pi| {
                let s: HashSet<usize> = uncovered
                    .iter()
                    .copied()
                    .filter(|&m| primes[pi].covers(m))
                    .collect();
                (pi, s)
            })
            .collect();

        remaining_primes.clear();
        for (i, (pi, si)) in covs.iter().enumerate() {
            if si.is_empty() {
                continue;
            }
            let dominated = covs.iter().enumerate().any(|(j, (pj, sj))| {
                if i == j {
                    return false;
                }
                if si.is_subset(sj) {
                    // Dominated if strictly smaller coverage, or equal coverage with worse/equal literal count
                    if si.len() < sj.len() {
                        return true;
                    }
                    if si.len() == sj.len() {
                        let u_i = primes[*pi].unknown_count();
                        let u_j = primes[*pj].unknown_count();
                        return u_j > u_i || (u_j == u_i && *pj < *pi);
                    }
                }
                false
            });
            if !dominated {
                remaining_primes.push(*pi);
            }
        }
        if remaining_primes.len() != before_len {
            changed = true;
        }

        if !changed {
            break;
        }
    }

    // 3. Petrick's method for cyclic core
    if !uncovered.is_empty() && !remaining_primes.is_empty() {
        let mut sop_sets: Vec<BTreeSet<usize>> = vec![BTreeSet::new()];
        for &m in &uncovered {
            let options: Vec<usize> = remaining_primes
                .iter()
                .copied()
                .filter(|&pi| primes[pi].covers(m))
                .collect();
            let mut next_sop: Vec<BTreeSet<usize>> = Vec::new();
            for existing in &sop_sets {
                for &opt in &options {
                    let mut comb = existing.clone();
                    comb.insert(opt);
                    next_sop.push(comb);
                }
            }
            // Absorption: drop supersets
            next_sop.sort_by_key(|s| s.len());
            let mut absorbed: Vec<BTreeSet<usize>> = Vec::new();
            for s in next_sop {
                if !absorbed.iter().any(|a| a.is_subset(&s)) {
                    absorbed.push(s);
                }
            }
            // Keep bounded if huge cyclic core
            absorbed.truncate(512);
            sop_sets = absorbed;
        }

        if let Some(best) = sop_sets.into_iter().min_by(|a, b| {
            a.len().cmp(&b.len()).then_with(|| {
                let lit_a: u32 = a.iter().map(|&pi| primes[pi].unknown_count()).sum();
                let lit_b: u32 = b.iter().map(|&pi| primes[pi].unknown_count()).sum();
                lit_b.cmp(&lit_a) // maximize unknown count (= minimize literals)
            })
        }) {
            for pi in best {
                chosen.push(primes[pi]);
            }
        }
    }

    // Sort deterministically for clean output
    chosen.sort_by_key(|imp| (imp.values, imp.unknowns));
    let terms: Vec<Expression> = chosen
        .into_iter()
        .map(|imp| imp.to_expression(vars, format))
        .collect();

    if terms.is_empty() {
        return Expression::Constant(format == OutputFormat::ProductOfSums);
    }
    if terms.len() == 1 {
        return terms.into_iter().next().unwrap();
    }
    match format {
        OutputFormat::SumOfProducts => Expression::Or(terms),
        OutputFormat::ProductOfSums => Expression::And(terms),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KMapGroup {
    pub implicant: Implicant,
    pub rows: Vec<usize>,
}

/// Computes visual Karnaugh-map prime groups matching `compute_minimal`.
pub fn compute_kmap_groups(
    table: &TruthTable,
    col: usize,
    vars: &[String],
    format: OutputFormat,
) -> Vec<KMapGroup> {
    let n = vars.len();
    if n == 0 || n > 6 {
        return Vec::new();
    }
    let expr = compute_minimal(table, col, vars, format);
    let _ = expr;
    let row_count = 1usize << n;
    let target = match format {
        OutputFormat::SumOfProducts => Entry::One,
        OutputFormat::ProductOfSums => Entry::Zero,
    };

    // Re-collect prime groups directly from table via minimal cover
    let mut covered_needed = Vec::new();
    for r in 0..row_count {
        if table.get(r, col) == target {
            covered_needed.push(r);
        }
    }
    if covered_needed.is_empty() {
        return Vec::new();
    }

    // Build all valid implicants covering target|DontCare, greedy/minimal cover
    let mut valid_imps = Vec::new();
    for unknowns in 0..row_count {
        for base in 0..row_count {
            if (base & unknowns) != 0 {
                continue;
            }
            let imp = Implicant {
                unknowns,
                values: base,
            };
            let mut ok = true;
            let mut hits_target = false;
            for r in 0..row_count {
                if imp.covers(r) {
                    let e = table.get(r, col);
                    if e == target {
                        hits_target = true;
                    } else if e != Entry::DontCare {
                        ok = false;
                        break;
                    }
                }
            }
            if ok && hits_target {
                valid_imps.push(imp);
            }
        }
    }

    // Keep maximal primes only
    let primes: Vec<Implicant> = valid_imps
        .iter()
        .copied()
        .filter(|&a| {
            !valid_imps.iter().any(|&b| {
                a != b && (a.unknowns & b.unknowns) == a.unknowns && b.covers(a.values)
            })
        })
        .collect();

    let mut uncovered: BTreeSet<usize> = covered_needed.into_iter().collect();
    let mut groups = Vec::new();
    while !uncovered.is_empty() {
        let Some(&best) = primes.iter().max_by_key(|imp| {
            (
                uncovered.iter().filter(|&&r| imp.covers(r)).count(),
                imp.unknown_count(),
            )
        }) else {
            break;
        };
        let rows: Vec<usize> = (0..row_count).filter(|&r| best.covers(r)).collect();
        for &r in &rows {
            uncovered.remove(&r);
        }
        groups.push(KMapGroup {
            implicant: best,
            rows,
        });
    }
    groups
}
