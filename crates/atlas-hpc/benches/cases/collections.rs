use super::measure::benchmark;
use atlas_hpc::{
    BitSet, Direction, EpochStamps, IntPairIndex, KeyedHeap, LabelGroups, NumericKey, RadixScratch,
    RecordQueue, SmallIntSet, TopK, Worklist,
};
use std::{
    cmp::Reverse,
    collections::{BinaryHeap, HashMap, HashSet, VecDeque},
    hint::black_box,
};

fn membership(n: usize, stride: usize) {
    println!("# membership, cell stride {stride}, two visits");
    benchmark(
        "bitset",
        n,
        || BitSet::new(n),
        |seen| {
            seen.clear_all();
            (0..n)
                .step_by(stride)
                .cycle()
                .take(2 * n.div_ceil(stride))
                .filter(|&i| seen.add(i))
                .count()
        },
    );
    benchmark(
        "epoch stamps",
        n,
        || EpochStamps::<()>::new(n),
        |seen| {
            seen.begin();
            (0..n)
                .step_by(stride)
                .cycle()
                .take(2 * n.div_ceil(stride))
                .filter(|&i| seen.mark(i))
                .count()
        },
    );
    benchmark("hash set", n, HashSet::<usize>::new, |seen| {
        seen.clear();
        (0..n)
            .step_by(stride)
            .cycle()
            .take(2 * n.div_ceil(stride))
            .filter(|&i| seen.insert(i))
            .count()
    });
}

fn ordering(keys: &[u32]) {
    let n = keys.len();
    benchmark(
        "stable radix indices",
        n,
        || (RadixScratch::default(), Vec::new()),
        |(scratch, out)| {
            scratch
                .order_into(&[NumericKey::Unsigned(keys)], Direction::Ascending, out)
                .unwrap();
            black_box(out).len()
        },
    );
    benchmark("comparison indices", n, Vec::new, |out| {
        out.clear();
        out.extend(0..n);
        out.sort_unstable_by_key(|&i| (keys[i], i));
        black_box(out).len()
    });
    benchmark(
        "columnar heap",
        n,
        || KeyedHeap::new([Direction::Ascending], Direction::Ascending),
        |heap| {
            for (i, &v) in keys.iter().enumerate() {
                heap.push(i as u32, [f64::from(v)]);
            }
            std::iter::from_fn(|| heap.pop()).fold(0, |count, v| count ^ black_box(v.0 as usize))
        },
    );
    benchmark("binary heap", n, BinaryHeap::new, |heap| {
        for (i, &v) in keys.iter().enumerate() {
            heap.push(Reverse((v, i as u32)));
        }
        std::iter::from_fn(|| heap.pop()).fold(0, |count, v| count ^ black_box(v.0 .1 as usize))
    });
}
fn queues(n: usize) {
    benchmark("record queue", n, RecordQueue::<2>::default, |q| {
        for i in 0..n {
            q.push(i as u32, [i as f64, 1.]);
        }
        std::iter::from_fn(|| q.pop()).fold(0, |count, v| count ^ black_box(v).0 as usize)
    });
    benchmark("deque of records", n, VecDeque::new, |q| {
        for i in 0..n {
            q.push_back((i as u32, [i as f64, 1.]));
        }
        std::iter::from_fn(|| q.pop_front()).fold(0, |count, v| count ^ black_box(v).0 as usize)
    });
    benchmark(
        "worklist",
        n,
        || Worklist::new(n),
        |w| {
            for i in 0..n as u32 {
                w.add(i);
                w.add(i);
            }
            std::iter::from_fn(|| w.take()).fold(0, |count, v| count ^ black_box(v as usize))
        },
    );
    benchmark(
        "deque and hash set",
        n,
        || (VecDeque::new(), HashSet::new()),
        |(q, set)| {
            for i in 0..n as u32 {
                for _ in 0..2 {
                    if set.insert(i) {
                        q.push_back(i);
                    }
                }
            }
            std::iter::from_fn(|| q.pop_front()).fold(0, |count, v| {
                set.remove(&v);
                count ^ black_box(v as usize)
            })
        },
    );
}
fn indices(keys: &[u32]) {
    let n = keys.len();
    benchmark("integer pair index", n, IntPairIndex::default, |pairs| {
        pairs.clear();
        keys.iter()
            .map(|&x| pairs.include((x % 997) as i32, (x % 37) as i32))
            .sum()
    });
    benchmark("hash map pair ids", n, HashMap::new, |pairs| {
        pairs.clear();
        keys.iter()
            .map(|&x| {
                let next = pairs.len();
                *pairs
                    .entry(((x % 997) as i32, (x % 37) as i32))
                    .or_insert(next)
            })
            .sum()
    });
    let labels: Vec<_> = keys.iter().map(|x| (x % 256) as i32).collect();
    benchmark("packed label groups", n, LabelGroups::default, |groups| {
        groups.rebuild(&labels, 256);
        black_box(groups).members_of(0).len()
    });
    benchmark(
        "nested label vectors",
        n,
        || vec![Vec::new(); 256],
        |groups| {
            groups.iter_mut().for_each(Vec::clear);
            for (i, &label) in labels.iter().enumerate() {
                groups[label as usize].push(i);
            }
            black_box(groups)[0].len()
        },
    );
}
pub(super) fn run() {
    for n in [8, 32, 256] {
        ordered_membership(n);
    }
    for n in [4096, 131_072] {
        membership(n, 1);
        membership(n, 64);
        let keys: Vec<_> = (0..n as u32)
            .map(|i| i.wrapping_mul(2654435761).rotate_left(9))
            .collect();
        ordering(&keys);
        top_k(&keys);
        queues(n);
        indices(&keys);
    }
}

fn ordered_membership(n: usize) {
    benchmark("small integer set", n, SmallIntSet::default, |set| {
        set.clear();
        for i in (0..n as i32).chain(0..n as i32) {
            set.add(i);
        }
        black_box(set.items()).len()
    });
    benchmark(
        "ordered ids and hash set",
        n,
        || (Vec::new(), HashSet::new()),
        |(order, set)| {
            order.clear();
            set.clear();
            for i in (0..n as i32).chain(0..n as i32) {
                if set.insert(i) {
                    order.push(i);
                }
            }
            black_box(order).len()
        },
    );
}

fn top_k(keys: &[u32]) {
    const K: usize = 32;
    let packed = || {
        let mut top = TopK::new(K);
        for (i, &score) in keys.iter().enumerate() {
            top.consider(i as u32, f64::from(score));
        }
        top.best()
    };
    let standard = || {
        let mut heap = BinaryHeap::with_capacity(K);
        for (i, &score) in keys.iter().enumerate() {
            let item = (Reverse(score), i as u32);
            if heap.len() < K {
                heap.push(item);
            } else if item < *heap.peek().unwrap() {
                *heap.peek_mut().unwrap() = item;
            }
        }
        heap.into_sorted_vec()
            .into_iter()
            .map(|(_, id)| id)
            .collect::<Vec<_>>()
    };
    assert_eq!(packed(), standard());
    benchmark("top 32", keys.len(), || (), |_| black_box(packed()).len());
    benchmark(
        "binary heap top 32",
        keys.len(),
        || (),
        |_| black_box(standard()).len(),
    );
}
