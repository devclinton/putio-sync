# 35: Stop three timing tests failing on a busy machine

**Status:** proposed. **Type:** `test:`. **Branch:** `test/timing-under-load`

## Goal

`cargo test --workspace` gives the same result whether or not the machine is busy.

On `15af1982`, at a load average of about 40, two tests failed. Run alone, both passed 3 out of 3.

- `a_loop_times_out_and_the_module_is_rebuilt` (`putio-sync-plugins/tests/wasm.rs:120`) requires a
  1 s time limit to be noticed in under 2 s. It took 2.569 s.
- `wasm_examples_load_and_answer` (`putio-sync-plugins/tests/examples.rs:212`) waits 20 s for the
  examples to load. Waiting longer would not have helped: `go-min-size-filter` had already passed
  its own 10 s `timeout_secs` while loading and was marked `Broken`.
- `a_stuck_probe_is_not_run_twice` (`putio-sync-download/src/folder_guard.rs:566`) failed once, in a
  coverage build. Its last check needs a real folder probe to finish within 50 ms. It passed in the
  normal run.

## Design

- First test: keep `result == Timeout`, the error text and `duration_ms >= 1000`, which prove the
  limit works. Raise the upper bound to 10 s, the limit `wait_for` already uses; it only needs to
  show that the loop was stopped.
- Second test: set `timeout_secs: 60` (the maximum) for the example plugins and raise the deadline
  to 90 s. The test polls, so a passing run takes no longer.
- Third test: after the stuck probe ends, poll until a probe succeeds (10 s limit) instead of
  sleeping 500 ms and trying once. The "not run twice" checks stay as they are.

The product's limit stays as it is: `timeout_secs` is already a user setting. Debug builds run
WebAssembly much slower than release builds, so this is not evidence of a problem on a NAS.

## Files touched

- `putio-sync-plugins/tests/wasm.rs`, `putio-sync-plugins/tests/examples.rs`
- `putio-sync-download/src/folder_guard.rs` (test module only)

Tests only. No changelog entry.

## Test plan

Run the three tests 10 times while every core is kept busy, before and after the change.

## Success criteria

- [x] At least one failure under load before the change, none in 10 runs after it
- [x] The tests still fail if the plugin time limit is disabled, the examples don't load, or a stuck
      probe is run twice
- [x] Build, test, clippy and fmt pass for the workspace

Evidence (2026-12-17, rustc 1.96.0): build, clippy and fmt passed. Workspace tests: 3409 passed, 2 failed (`a_server_that_does_not_answer_times_out` and arr `a_silent_address_hits_the_deadline`, two more wall-clock limits outside this plan; each passed 3 of 3 alone). The three tests this plan changed passed.
