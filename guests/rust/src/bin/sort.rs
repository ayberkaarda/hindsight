//! Sorts numbers in several ways. Much computing, much memory, no input.

fn numbers(count: usize) -> Vec<u32> {
    let mut state = 0x2545_f491_u32;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state
    };
    (0..count).map(|_| next()).collect()
}

fn heap_sort(values: &mut [u32]) {
    fn sink(values: &mut [u32], mut parent: usize) {
        while 2 * parent + 1 < values.len() {
            let mut child = 2 * parent + 1;
            if child + 1 < values.len() && values[child] < values[child + 1] {
                child += 1;
            }
            if values[parent] >= values[child] {
                return;
            }
            values.swap(parent, child);
            parent = child;
        }
    }
    for parent in (0..values.len() / 2).rev() {
        sink(values, parent);
    }
    for end in (1..values.len()).rev() {
        values.swap(0, end);
        sink(&mut values[..end], 0);
    }
}

fn main() {
    let count = std::env::args().nth(1).and_then(|count| count.parse().ok()).unwrap_or(200_000);
    let values = numbers(count);
    let mut heap = values.clone();
    heap_sort(&mut heap);
    let mut merge = values.clone();
    merge.sort();
    let mut quick = values;
    quick.sort_unstable();
    assert!(heap == merge && merge == quick);
    let mean = heap.iter().map(|value| f64::from(*value)).sum::<f64>() / count as f64;
    println!("sorted {count} numbers, mean {mean:.3}");
}
