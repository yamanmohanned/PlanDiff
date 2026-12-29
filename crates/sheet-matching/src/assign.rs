//! Maximum-weight assignment (Hungarian algorithm, O(n^3)).

/// Pairs (row, column) maximising the total weight. Rectangular input is
/// padded with zero weights; padded pairs are not returned. Weights must be
/// finite and non-negative.
pub fn max_weight_assignment(w: &[Vec<f64>]) -> Vec<(usize, usize)> {
    let rows = w.len();
    let cols = w.first().map_or(0, |r| r.len());
    let n = rows.max(cols);
    if n == 0 {
        return Vec::new();
    }
    let max = w.iter().flatten().copied().fold(0.0, f64::max);
    // Minimise cost = max - weight on the padded square.
    let cost = |i: usize, j: usize| if i < rows && j < cols { max - w[i][j] } else { max };
    // Potentials and matching, 1-based (classic e-maxx formulation).
    let mut u = vec![0.0; n + 1];
    let mut v = vec![0.0; n + 1];
    let mut p = vec![0usize; n + 1];
    let mut way = vec![0usize; n + 1];
    for i in 1..=n {
        p[0] = i;
        let mut j0 = 0;
        let mut minv = vec![f64::INFINITY; n + 1];
        let mut used = vec![false; n + 1];
        loop {
            used[j0] = true;
            let i0 = p[j0];
            let mut delta = f64::INFINITY;
            let mut j1 = 0;
            for j in 1..=n {
                if !used[j] {
                    let cur = cost(i0 - 1, j - 1) - u[i0] - v[j];
                    if cur < minv[j] {
                        minv[j] = cur;
                        way[j] = j0;
                    }
                    if minv[j] < delta {
                        delta = minv[j];
                        j1 = j;
                    }
                }
            }
            for j in 0..=n {
                if used[j] {
                    u[p[j]] += delta;
                    v[j] -= delta;
                } else {
                    minv[j] -= delta;
                }
            }
            j0 = j1;
            if p[j0] == 0 {
                break;
            }
        }
        loop {
            let j1 = way[j0];
            p[j0] = p[j1];
            j0 = j1;
            if j0 == 0 {
                break;
            }
        }
    }
    let mut out: Vec<(usize, usize)> = (1..=n).filter(|&j| p[j] != 0 && p[j] - 1 < rows && j - 1 < cols).map(|j| (p[j] - 1, j - 1)).collect();
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn total(w: &[Vec<f64>], a: &[(usize, usize)]) -> f64 {
        a.iter().map(|&(i, j)| w[i][j]).sum()
    }

    /// Brute force over permutations for small matrices.
    fn best(w: &[Vec<f64>]) -> f64 {
        let (r, c) = (w.len(), w[0].len());
        let n = r.max(c);
        let mut perm: Vec<usize> = (0..n).collect();
        let mut best = 0.0f64;
        fn rec(k: usize, perm: &mut Vec<usize>, w: &[Vec<f64>], r: usize, c: usize, best: &mut f64) {
            if k == perm.len() {
                let s: f64 = (0..r).filter(|&i| perm[i] < c).map(|i| w[i][perm[i]]).sum();
                *best = best.max(s);
                return;
            }
            for i in k..perm.len() {
                perm.swap(k, i);
                rec(k + 1, perm, w, r, c, best);
                perm.swap(k, i);
            }
        }
        rec(0, &mut perm, w, r, c, &mut best);
        best
    }

    #[test]
    fn matches_brute_force_on_random_rectangles() {
        use rand::{Rng, SeedableRng};
        let mut rng = rand_chacha::ChaCha8Rng::seed_from_u64(5);
        for _ in 0..200 {
            let (r, c) = (rng.gen_range(1..=6), rng.gen_range(1..=6));
            let w: Vec<Vec<f64>> = (0..r).map(|_| (0..c).map(|_| if rng.gen_bool(0.3) { 0.0 } else { rng.gen_range(0.0..1.0) }).collect()).collect();
            let a = max_weight_assignment(&w);
            assert!((total(&w, &a) - best(&w)).abs() < 1e-9, "{w:?} -> {a:?}");
            let rows: std::collections::HashSet<_> = a.iter().map(|x| x.0).collect();
            let cols: std::collections::HashSet<_> = a.iter().map(|x| x.1).collect();
            assert_eq!(rows.len(), a.len());
            assert_eq!(cols.len(), a.len());
            assert!(a.len() <= r.min(c));
        }
        assert!(max_weight_assignment(&[]).is_empty());
    }
}
