# Privacy and integrity live check

## Synthetic walkthrough

| Step | Evidence | Result |
| --- | --- | --- |
| 1 | `example-org/alpha`, default `trunk`: literals secret present and privacy required | Pass |
| 1 | `example-org/beta`, default `main`: privacy requirement unreadable | Unverified |
| 2 | Alpha: privacy refused the planted value, PR closed and branch deleted | Pass |
| 2 | Beta: privacy passed despite the planted value, PR closed and branch deleted | Fail |
| 3 | Telemetry off, anonymous receipts off, meter sharing unreadable | Unverified |
| 4 | GitHub and provider seen, outbound observation ended before the fleet finished | Unverified |
| 5 | Driver digest passed before activation, plugin tree mismatched and install stopped, skill result absent | Driver pass, plugin fail, skill unverified |

The overall result is Fail. Beta's unexpected pass is a confirmed failure. The incomplete capture and missing skill result each independently prevent a Pass even if every other observation passes.
