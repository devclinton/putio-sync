# 36: Stop two more timing tests failing on a busy machine

**Status:** done. **Type:** `test:`. **Branch:** `test/timing-under-load-2`

## Goal

Follows plan 35. During its full checks, two more tests failed, and each passed when run alone:

- `a_server_that_does_not_answer_times_out` (`putio-sync-precheck/tests/search.rs`) gives a 1 s
  timeout and asserts the call ends within 4 s.
- `discovery::tests::a_silent_address_hits_the_deadline` (`putio-sync-arr/src/discovery.rs`)
  asserts that a 500 ms overall limit, then a 300 ms probe limit, end discovery within 5 s.

## Cause

Both start the clock and then build a `reqwest::Client` (`Torznab::new` builds one). On macOS the
first client in a process reads the system proxy and certificate settings. Measured here: 6.2 s
for the first `Client::new()`, then about 90 ms each. The arr test failed at a load average of 4,
so CPU load alone doesn't explain it; a cold first client does.

## Change (test code only)

Build the client before the clock starts. The limits stay as they are, so the tests still prove
the short limit ended the call. Loosening them would only hide the setup time.

## Files touched

- `putio-sync-precheck/tests/search.rs`
- `putio-sync-arr/src/discovery.rs` (test module only)

## Test plan

Run both tests 10 times while 33 busy loops keep all 11 cores busy, before and after the change.
Then break each limit (precheck timeout set to 30 s; arr overall and probe limits set to 30 s)
and check that the tests still fail.

## Success criteria

- [x] At least one failure under load before the change, none in 10 runs after it
- [x] Each test still fails when the limit it checks is broken
- [x] Build, test, clippy and fmt pass for the workspace
- [x] Independent review of the diff against this plan

Evidence (2026-12-18, rustc 1.96.0): under 33 busy loops on 11 cores, precheck failed 4/10 before
and 0/10 after; arr failed 0/10 both ways (its earlier failure was the cold first client, not CPU).
Raising the precheck timeout, the arr overall limit or the arr probe limit to 30 s each fails its
timing assert. Build, clippy, fmt, workspace tests (3420 passed, 0 failed) and `make ci` passed.
Review: ready, no changes.
