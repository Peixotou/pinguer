//! Measurements of the runtime's formatting and output buffering.
//!
//! Run with `cargo bench -p pinguer_runtime --bench output`. Each value is
//! the fastest of several runs, in nanoseconds per value formatted or per
//! byte written. Output goes to `io::sink`, so the operating system's cost
//! of writing is not included. Nothing is asserted: this is a measurement
//! tool, and timings depend on the machine.

#![allow(clippy::print_stdout)] // Printing the measurements is the purpose.

use std::hint::black_box;
use std::io;
use std::time::{Duration, Instant};

use pinguer_runtime::format;
use pinguer_runtime::output::Buffer;

const RUNS: usize = 5;
const VALUES: usize = 1_000_000;

/// Pseudo-random bit patterns.
fn bits() -> Vec<u64> {
    let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
    (0..VALUES)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        })
        .collect()
}

/// Runs `f` `RUNS` times and returns the fastest duration.
fn fastest(mut f: impl FnMut()) -> Duration {
    (0..RUNS)
        .map(|_| {
            let start = Instant::now();
            f();
            start.elapsed()
        })
        .min()
        .unwrap_or_default()
}

fn per(duration: Duration, count: usize) -> f64 {
    duration.as_secs_f64() * 1e9 / count as f64
}

fn main() {
    let bits = bits();
    let mut total = 0usize;
    let mut measure = |name: &str, f: &dyn Fn(u64) -> usize| {
        let duration = fastest(|| {
            for &value in &bits {
                total = total.wrapping_add(black_box(f(value)));
            }
        });
        println!("{name:<28} {:>8.1} ns/value", per(duration, bits.len()));
    };
    measure("unsigned", &|v| format::unsigned(v).as_bytes().len());
    measure("signed", &|v| {
        format::signed(v.cast_signed()).as_bytes().len()
    });
    measure("f64 (random bits)", &|v| {
        format::float64(f64::from_bits(v)).as_bytes().len()
    });
    measure("f64 (0 to 1,000,000)", &|v| {
        format::float64((v % 1_000_000) as f64 / 8.0)
            .as_bytes()
            .len()
    });
    measure("f32 (random bits)", &|v| {
        format::float32(f32::from_bits(v as u32)).as_bytes().len()
    });
    measure("char", &|v| {
        format::character((v % 0x11_0000) as u32).map_or(0, |text| text.as_bytes().len())
    });

    // Lines of 1 to 80 bytes, as printing typically produces.
    let lines: Vec<Vec<u8>> = bits
        .iter()
        .map(|&v| vec![b'x'; 1 + (v % 80) as usize])
        .collect();
    let bytes: usize = lines.iter().map(Vec::len).sum();
    let duration = fastest(|| {
        let mut buffer = Buffer::new();
        let mut sink = io::sink();
        for line in &lines {
            let _ = buffer.write(black_box(line), &mut sink);
        }
        let _ = buffer.flush(&mut sink);
    });
    println!(
        "{:<28} {:>8.3} ns/byte ({:.0} MB/s)",
        "buffered lines",
        per(duration, bytes),
        bytes as f64 / duration.as_secs_f64() / 1e6
    );
    println!("\nfastest of {RUNS} runs of {VALUES} values; checksum {total}");
}
