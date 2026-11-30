//! Run with make test-perf. Inputs and verification run outside the measured work.
pub fn benchmark<S>(name: &str, n: usize, setup: impl Fn() -> S, run: impl Fn(&mut S) -> usize) {
    use allocation_counter::{measure, AllocationInfo};
    use std::{hint::black_box, time::Instant};

    fn row(name: &str, n: usize, mode: &str, base: i64, mut run: impl FnMut()) {
        let mut times = [0u128; 7];
        for time in &mut times {
            let start = Instant::now();
            run();
            *time = start.elapsed().as_nanos();
        }
        times.sort_unstable();
        let AllocationInfo {
            count_total,
            bytes_total,
            bytes_max,
            ..
        } = measure(run);
        println!(
            "{name:<24} {n:>8} {mode:5} {:>10.1} {count_total:>8} {bytes_total:>12} {:>12}",
            times[3] as f64 / 1000.,
            base + bytes_max as i64
        );
    }
    row(name, n, "cold", 0, || {
        black_box(run(&mut setup()));
    });
    let mut state = None;
    let retained = measure(|| {
        let mut work = setup();
        black_box(run(&mut work));
        state = Some(work);
    })
    .bytes_current;
    let mut state = state.unwrap();
    row(name, n, "warm", retained, || {
        black_box(run(&mut state));
    });
}
pub fn heading() {
    println!(
        "workload                    items mode   median_us   allocs  allocated_B  peak_live_B"
    );
}
