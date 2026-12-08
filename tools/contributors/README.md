# Contributor credit tool

`tools/contributors/credit.py` records credit for a verified merged contribution under [`contracts/contributions.v1.md`](../../contracts/contributions.v1.md):

- Updates `CONTRIBUTORS.md` with one row per login (matched case-insensitively), setting both first and latest on the first merge and updating only latest on later merges.
- Writes `changes/<credit_ticket>.md` ending with `, with thanks to @<login>.` for the linked credit ticket (`Closes #<credit_ticket>`), keeping `tools/release/entry.py` compatible without changing the collector or fleet router.
- Optionally prepares a local branch and commit (`--commit`) and prints the pull request draft JSON for normal fleet review. It performs no network calls and never merges.

Offline tests: `python3 -I tools/contributors/test_credit.py`.
