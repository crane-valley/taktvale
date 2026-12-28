/// The memory one transient needs, as its device reports it. Items of different
/// `class` never share memory.
#[derive(Clone, Copy, Debug)]
pub struct Footprint {
    pub size: u64,
    pub align: u64,
    pub class: u32,
    pub span: (u32, u32),
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Placement {
    pub offsets: Vec<u64>,
    pub shares: Vec<Vec<usize>>,
    pub sizes: Vec<(u32, u64)>,
}

pub fn place(items: &[Footprint]) -> Placement {
    let mut order: Vec<usize> = (0..items.len()).collect();
    order.sort_by_key(|&i| (std::cmp::Reverse(items[i].size), i));
    let mut offsets = vec![0u64; items.len()];
    let mut done: Vec<usize> = vec![];
    let end = |offsets: &[u64], i: usize| offsets[i] + items[i].size;
    for i in order {
        let item = items[i];
        let mut taken: Vec<(u64, u64)> = done
            .iter()
            .filter(|&&j| {
                let other = items[j];
                other.class == item.class
                    && other.span.0 <= item.span.1
                    && item.span.0 <= other.span.1
            })
            .map(|&j| (offsets[j], end(&offsets, j)))
            .collect();
        taken.sort_unstable();
        let mut at = 0u64;
        for (from, to) in taken {
            if at + item.size <= from {
                break;
            }
            at = at.max(to.next_multiple_of(item.align));
        }
        offsets[i] = at;
        done.push(i);
    }
    let overlap = |a: usize, b: usize| {
        a != b
            && items[a].class == items[b].class
            && offsets[a] < end(&offsets, b)
            && offsets[b] < end(&offsets, a)
    };
    let shares = (0..items.len())
        .map(|i| (0..items.len()).filter(|&j| overlap(i, j)).collect())
        .collect();
    let mut sizes: Vec<(u32, u64)> = vec![];
    for (i, item) in items.iter().enumerate() {
        let top = end(&offsets, i);
        match sizes.iter_mut().find(|s| s.0 == item.class) {
            Some(s) => s.1 = s.1.max(top),
            None => sizes.push((item.class, top)),
        }
    }
    Placement {
        offsets,
        shares,
        sizes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(size: u64, first: u32, last: u32) -> Footprint {
        Footprint {
            size,
            align: 64,
            class: 0,
            span: (first, last),
        }
    }

    #[test]
    fn items_share_memory_only_across_time() {
        let p = place(&[
            item(100, 0, 1),
            item(100, 1, 2),
            item(90, 2, 3),
            item(64, 0, 3),
        ]);
        assert_eq!(p.shares[0], [2]);
        assert_eq!(p.shares[2], [0]);
        assert!(p.shares[1].is_empty() && p.shares[3].is_empty());
        assert!(p.offsets.iter().all(|o| o % 64 == 0));
        assert_eq!(p.sizes, [(0, 320)]);
    }

    #[test]
    fn classes_never_share() {
        let mut other = item(100, 2, 3);
        other.class = 1;
        let p = place(&[item(100, 0, 1), other]);
        assert!(p.shares.iter().all(Vec::is_empty));
        assert_eq!(p.sizes, [(0, 100), (1, 100)]);
    }
}
