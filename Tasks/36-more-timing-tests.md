# 36: Stop two more timing tests failing on a busy machine

**Status:** in progress. **Type:** `test:`. **Branch:** `test/timing-under-load-2`

## Goal

Follows plan 35. During its full checks, two more tests failed while the machine was busy, and
each passed 3 out of 3 when run alone (about 1.9 s against limits of 4–5 s):

- `a_server_that_does_not_answer_times_out` (`putio-sync-precheck/tests/search.rs`) gives a 1 s
  timeout and asserts the whole call ends within 4 s.
- `discovery::tests::a_silent_address_hits_the_deadline` (`putio-sync-arr/src/discovery.rs`)
  asserts that a 500 ms overall limit, and then a 300 ms probe limit, each end discovery within
  5 s while the other limit is 30 s. Its first half also needs the Radarr mock found inside 500 ms.

Each upper bound is there to show the short limit ended the call, not the long one or none.
It can be much looser and still prove that, as long as it stays well below the alternative.

## Change (test code only)

- precheck: upper bound 4 s → 15 s. The lower-level guard (`SearchError::Timeout`) is kept.
- arr: both upper bounds 5 s → 15 s, half of the 30 s alternative. The overall limit in the first
  half goes from 500 ms to 2 s, so the Radarr mock is still found on a busy machine; that limit is
  still 15 times shorter than the 30 s probe limit it must beat.

## Files touched

- `putio-sync-precheck/tests/search.rs`
- `putio-sync-arr/src/discovery.rs` (test module only)

## Test plan

Run both tests 10 times while 33 busy loops keep all 11 cores busy, before and after the change.
Then break each limit (no timeout for precheck; overall and probe limits ignored for arr) and
check that the tests still fail.

## Success criteria

- [ ] At least one failure under load before the change, none in 10 runs after it
- [ ] Each test still fails when the limit it checks is broken
- [ ] Build, test, clippy and fmt pass for the workspace
- [ ] Independent review of the diff against this plan
