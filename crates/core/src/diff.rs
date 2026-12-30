//! Differenze fra due sequenze di parole (Myers), per il confronto fra documenti.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Same(usize, usize),
    Removed(usize),
    Added(usize),
}

pub fn diff<T: PartialEq>(a: &[T], b: &[T]) -> Vec<Change> {
    let pre = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let suf = a[pre..].iter().rev().zip(b[pre..].iter().rev()).take_while(|(x, y)| x == y).count();
    let (ma, mb) = (&a[pre..a.len() - suf], &b[pre..b.len() - suf]);
    let mut out: Vec<Change> = (0..pre).map(|i| Change::Same(i, i)).collect();
    middle(ma, mb, pre, &mut out);
    out.extend((0..suf).map(|i| Change::Same(a.len() - suf + i, b.len() - suf + i)));
    out
}

fn middle<T: PartialEq>(a: &[T], b: &[T], off: usize, out: &mut Vec<Change>) {
    let (n, m) = (a.len() as isize, b.len() as isize);
    // oltre questo numero di differenze le pagine sono semplicemente diverse
    let max = (n + m).min(1500);
    let width = (2 * max + 2) as usize;
    let mut v = vec![0isize; width + 1];
    let mut trace = Vec::new();
    let mut found = None;
    'search: for d in 0..=max {
        trace.push(v.clone());
        let mut k = -d;
        while k <= d {
            let at = |k: isize| (k + max) as usize;
            let mut x = if k == -d || (k != d && v[at(k - 1).min(width)] < v[at(k + 1)]) { v[at(k + 1)] } else { v[at(k - 1)] + 1 };
            let mut y = x - k;
            while x < n && y < m && a[x as usize] == b[y as usize] {
                x += 1;
                y += 1;
            }
            v[at(k)] = x;
            if x >= n && y >= m {
                found = Some(d);
                break 'search;
            }
            k += 2;
        }
    }
    let Some(found) = found else {
        out.extend((0..a.len()).map(|i| Change::Removed(off + i)));
        out.extend((0..b.len()).map(|i| Change::Added(off + i)));
        return;
    };
    let (mut x, mut y, mut back) = (n, m, Vec::new());
    for d in (0..=found).rev() {
        let v = &trace[d as usize];
        let at = |k: isize| (k + max) as usize;
        let k = x - y;
        let pk = if d == 0 { 0 } else if k == -d || (k != d && v[at(k - 1)] < v[at(k + 1)]) { k + 1 } else { k - 1 };
        let (px, py) = if d == 0 { (0, 0) } else { (v[at(pk)], v[at(pk)] - pk) };
        while x > px && y > py {
            x -= 1;
            y -= 1;
            back.push(Change::Same(off + x as usize, off + y as usize));
        }
        if d > 0 {
            back.push(if x == px { Change::Added(off + py as usize) } else { Change::Removed(off + px as usize) });
            (x, y) = (px, py);
        }
    }
    out.extend(back.into_iter().rev());
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn finds_replaced_added_and_removed_words() {
        let a: Vec<_> = "il gatto nero dorme sul divano".split(' ').collect();
        let b: Vec<_> = "il cane nero dorme molto sul".split(' ').collect();
        let d = diff(&a, &b);
        let removed: Vec<_> = d.iter().filter_map(|c| if let Change::Removed(i) = c { Some(a[*i]) } else { None }).collect();
        let added: Vec<_> = d.iter().filter_map(|c| if let Change::Added(i) = c { Some(b[*i]) } else { None }).collect();
        assert_eq!((removed, added), (vec!["gatto", "divano"], vec!["cane", "molto"]));
        assert!(d.iter().all(|c| if let Change::Same(i, j) = c { a[*i] == b[*j] } else { true }));
    }
    #[test]
    fn handles_empty_sides() {
        assert!(diff::<u8>(&[], &[]).is_empty());
        assert_eq!(diff(&[1], &[]), vec![Change::Removed(0)]);
        assert_eq!(diff(&[], &[1]), vec![Change::Added(0)]);
    }
}
