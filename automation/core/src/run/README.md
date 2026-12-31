<!-- name: automation/core/src/run
description: How the runner repeats a failed HTTP step: which answers it retries, Retry-After, and why a step that may have written is not sent again. -->

# HTTP retries in an automation

The files of this folder are listed in [`automation/README.md`](../../../README.md). This page is about how a
failed HTTP step is repeated.

The runner handles timeouts and waiting. The HTTP plugin returns the response
immediately. With retry enabled, a GET, HEAD or OPTIONS response with status
429 or 503 can use the existing rate_limit policy. A decimal Retry-After in
seconds comes from headers.retry_after. The runner caps it at max_delay.
Missing or invalid seconds use the configured backoff. The final response
remains available to the automation when there is no retry left.

A write can reach a server before the caller times out. The runner marks
the branch and its ancestors before sending a write from a tool, tools.call
or agent step. It leaves parallel siblings independent. A child run has a
separate journal, so launching a live child also prevents automatic replay
of the launching step and its parents, even for a read-only child. Check the
child record or the remote service before a manual rerun.

Run cargo test -p cluaiz-automation --lib --test runner. The delay tests
cover 3 seconds, a 60 second response capped at 10 seconds and a 5 second
fallback. The parent test checks one POST dispatch versus two GET dispatches
when the following step fails once.

## Pending

| Check | Reason |
| --- | --- |
| Retry-After in HTTP date format | Requires wall clock conversion. |
| Propagate child write status | Allow safe retries of read-only children. |
