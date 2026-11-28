# MK17a rehearsal proof

Use the five observations in openwizdev/OpenWiz#3407 as the expected evidence
rows. The plausible failure is a guide that omits an observation, which product
tests cannot catch because they exercise the market flows, not this guide.

Before the guide, reading its Markdown evidence rows (an absent guide has zero
rows) and comparing them in order with Publish, Install, Two-factory count,
Referral and Sharing off failed with exit 1:

```text
AssertionError: expected five M11 evidence rows, found []
```
