# Benchmarks

The same work in Doll, Python and Rust, timed on one computer, with every answer checked
against Doll's. Run them yourself with:

```
python bench/run.py            # finds doll on PATH; --doll <path> to choose one
```

Each time is the best of five runs of the whole program, start-up included. Rust is
compiled with `rustc -O` first, which isn't timed.

## Results (Doll 0.12.0, December 2026)

| Benchmark | Program | Time | Answer | Same as Doll |
|---|---|---:|---|---|
| **loans**: 2,000 loans paid off monthly for 30 years in exact money (720,000 roundings to the cent) | Doll | 0.61 s | `462378896.61 USD` | — |
|  | Doll, interpreter only | 0.62 s | `462378896.61 USD` | yes |
|  | Python | 0.41 s | `462378896.61 USD` | yes |
|  | Python, float and round() | 0.27 s | `462378898.16 USD` | **no** |
|  | Rust (`rustc -O`) | 0.03 s | `462378896.61 USD` | yes |
| **sum**: The sum of 1/i² for 20 million i, in binary floating point | Doll | 0.16 s | `1.6449340168464586` | — |
|  | Doll, interpreter only | 11.16 s | `1.6449340168464586` | yes |
|  | Python | 1.41 s | `1.6449340168464586` | yes |
|  | Rust (`rustc -O`) | 0.03 s | `1.6449340168464586` | yes |

- Doll: doll 0.12.0
- Python: 3.13.5
- Rust: rustc 1.100.1 (20ddd0171 2026-11-25)
- Computer: Windows 11, AMD64, 12 logical processors

## What they show

- **Exact money is the point, not speed.** Doll keeps every cent exact. Here it is
  about as fast as Python's `decimal` module, and much slower than Rust's whole cents.
  The usual Python with floats and `round()` is 1.55 USD out after 720,000 roundings.
  Doll would not let that happen without the program saying `approximate`.
- **Number formulas run as machine code.** `basel` uses only whole and approximate
  numbers, so Doll compiles it with Cranelift: about 9 times faster than Python and 70
  times faster than Doll's own interpreter, with the same answer to the last digit. Rust
  is still about 5 times faster.
- Exact decimals and money run in the interpreter for now; native code for them is on the
  roadmap.

The programs are in `loans/` and `sum/`, one file per language.
