# rustypipe 0.11.4 (GPL-3.0), patched copy

Source: https://crates.io/crates/rustypipe/0.11.4

One change, 2027-01-01: `src/util/visitor_data.rs`, `new_visitor_data()` returns the network error
instead of calling `unwrap()` on it. Upstream panicked whenever a visitor ID had to be fetched
without a working connection, and with `panic = "abort"` that closed the whole app.
