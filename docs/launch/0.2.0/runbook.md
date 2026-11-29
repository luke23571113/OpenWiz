# OpenWiz 0.2.0 launch-day runbook

One stacked weekday spike in Pacific Time (`America/Los_Angeles`) for [spec #3865](https://github.com/openwizdev/OpenWiz/issues/3865) (LS7, [#3879](https://github.com/openwizdev/OpenWiz/issues/3879)), executed by the owner in [LS8 (#3882)](https://github.com/openwizdev/OpenWiz/issues/3882).

**Draft only:** no agent posts, schedules, uploads, or signs in to any platform. Only the owner approves each post file, posts from the owner's account (or the project X account where noted), and records each published link. Supporting Markdown (no `+++` header), so `tools/launch/check_posts.py` skips this file while checking the kit.

Authoritative rules: [Launch post kit](../README.md), [Reddit communities](../reddit-communities.md), [GitHub-trending star plan](github-trending.md), [feedback loop contract](../../../contracts/feedback-loop.v1.md), and [public writes](../../agents/public-writes.md).

## Release-published check

**Hard gate — complete every item before the first post (`12:01 AM PT`). If any item fails, stop and do not post.**

1. **Release `v0.2.0` is published ([RL11 #3544](https://github.com/openwizdev/OpenWiz/issues/3544)):** every gate from `python3 -I tools/release/gates.py 0.2.0` reads `pass` on `#3544`, the owner approved the exact `0.2.0` entry in [CHANGELOG.md](../../../CHANGELOG.md), GitHub release `v0.2.0` is published (not draft), the install line verified on a fresh machine, the launch recording (#3542) is public, and the profile PR (#3543) is merged.
2. **README and star-plan readiness ([github-trending.md](github-trending.md)):** `README.md` renders cleanly above the fold (one-line pitch, demo visual, `Install OpenWiz`, `openwiz --help`, plain real-user star line), `v0.2.0` release notes match `CHANGELOG.md`, and `tools/docs-commands/docs_commands.py README.md` exits `0`.
3. **Launch kit passes the checker:** every `+++` post file in `docs/launch/0.2.0/` (including the LS2 `#3871` video post files once ready) carries verbatim `claims` from the published `0.2.0` `CHANGELOG.md` entry, replaces placeholder dates (`2026-12-08`) with the chosen **weekday** launch date in PT, and passes `tools/launch/check_posts.py` with zero refusals.
4. **Media verified:** the 1270×760 synthetic/public Product Hunt gallery shots, the LS2 (`#3871`) rendered vertical cuts in `docs/launch/0.2.0/video/`, and the selected `video/x-fleet-walkthrough.mp4` cut for X are reviewed and ready.

```sh no-run: requires the published v0.2.0 GitHub release, live gh login, and a repository checkout with CHANGELOG.md
gh release view v0.2.0 -R openwizdev/OpenWiz --json tagName,isDraft,publishedAt,url
python3 -I tools/release/gates.py 0.2.0
python3 -I tools/launch/check_posts.py docs/launch/0.2.0 --changelog CHANGELOG.md
```

## Stacked launch-day schedule

Pick one **weekday** in Pacific Time (`America/Los_Angeles`) so Show HN lands around `8:00 AM PT` on a weekday. Every post file in the kit appears once below (`docs/launch/0.2.0/video/` is the single `9:00 AM PT` batch in the LS2 cut list's order, so this runbook needs no cut to exist yet).

| Time (PT) | Channel | Post file | Owner approval step | Who posts |
| --- | --- | --- | --- | --- |
| 12:01 AM PT | Product Hunt | `docs/launch/0.2.0/product-hunt.md` | Check name, tagline (<= 60 chars), verbatim 0.2.0 `claims`, 1270x760 synthetic/public gallery shots, maker comment, and no vote requests; set `status = "approved"`; after publishing, set `status = "posted"` and `posted_link`. | Owner (personal maker account) |
| 8:00 AM PT | Show HN (weekday) | `docs/launch/0.2.0/show-hn.md` | Write the final `Show HN:` title, first comment, and all replies from scratch in the owner's own words (per HN human-written rules), confirm the repo link works for readers, update verbatim `claims`, and set `status = "approved"`; after posting, set `status = "posted"` and `posted_link`. | Owner (personal HN account) |
| 9:00 AM PT | TikTok & YouTube Shorts (batch) | `docs/launch/0.2.0/video/` | Review every post file in `docs/launch/0.2.0/video/` in the LS2 (`#3871`) cut list's order: check each rendered vertical cut, captions, AI-content disclosure label, verbatim 0.2.0 `claims`, and links; set `status = "approved"` per file; after uploading via each platform's official route or by hand, set `status = "posted"` and `posted_link` on each file. | Owner (owner's official TikTok and YouTube accounts) |
| 10:00 AM PT | Reddit (`r/sideprojects`; then `r/ClaudeCode` at `11:30 AM PT`) | `docs/launch/0.2.0/reddit.md` | Re-check current subreddit rules and recent activity against [reddit-communities.md](../reddit-communities.md); edit to the owner's voice keeping disclosure lines; apply required flairs (`Showcase: Open Source` for `r/sideprojects`, `Built with Claude` for `r/ClaudeCode` or weekly showcase comment if judged a simple share); keep the two posts >= 90 minutes apart (`10:00 AM PT`, then `11:30 AM PT`); skip `r/opensource`, `r/programming`, and `r/selfhosted`; set `status = "approved"`, then `status = "posted"` and `posted_link`. | Owner (owner's personal Reddit account; never a bot or second account) |
| 10:15 AM PT | Indie Hackers | `docs/launch/0.2.0/indie-hackers.md` | Edit build story to the owner's voice keeping the disclosure line, verify verbatim `claims` and single repo link, and set `status = "approved"`; post once (no bulk cross-posting), then set `status = "posted"` and `posted_link`. | Owner (personal Indie Hackers account) |
| 10:30 AM PT | dev.to | `docs/launch/0.2.0/dev-to.md` | Verify walkthrough accuracy, DEV AI-assisted article disclosure, runnable commands, and verbatim `claims`, and set `status = "approved"`; after publishing, set `status = "posted"` and `posted_link`. | Owner (personal dev.to account) |
| 10:45 AM PT | X | `docs/launch/0.2.0/x.md` | Review all thread parts, confirm the approved LS2 cut (`video/x-fleet-walkthrough.mp4`) and captions match the copy, verify verbatim `claims`, and set `status = "approved"`; post the thread from the project account (and optionally one personal quote post on part 1), then set `status = "posted"` and `posted_link`. | Owner (project X account; optional personal quote post) |

### Approval and recording rules

- **Owner-only statuses ([docs/launch/README.md](../README.md)):** only the owner changes `status` from `draft` to `approved` (after checking copy, media, links, rules, and `claims`) and then to `posted` with a non-empty `posted_link`.
- **Evidence log ([LS8 #3882](https://github.com/openwizdev/OpenWiz/issues/3882)):** record every posted link, channel, and Pacific timestamp in `docs/evidence/3882/`.
- **Safe retry after a failed post or partial record:** before retrying any submission, verify on the channel profile and in `docs/evidence/3882/` whether the post already went live; if it did, record its existing URL in `posted_link` and `docs/evidence/3882/` without double-posting or overwriting earlier entries.
- **Real-user star plan ([github-trending.md](github-trending.md)):** plain star invitations stay in `README.md` top and the `v0.2.0` GitHub release notes only — never add upvote or star requests to post files, and never buy, trade, or automate engagement.
- **Companion supporting drafts (outside this spike):** `docs/launch/0.2.0/authority/` holds separate SEO/AEO supporting drafts from spec `#3513` (no `+++` headers, skipped by `tools/launch/check_posts.py`); the owner handles them separately.

## Launch-day support

All launch-day support routes **only** to GitHub Issues and GitHub Discussions — no separate helpdesk, Discord, Slack, or support email:

- **Bug reports and problems:** [GitHub Issues](https://github.com/openwizdev/OpenWiz/issues) via the "Report a problem" template ([`.github/ISSUE_TEMPLATE/feedback.yml`](../../../.github/ISSUE_TEMPLATE/feedback.yml), applying the `feedback` label) or the `feedback` skill under [`contracts/feedback-loop.v1.md`](../../../contracts/feedback-loop.v1.md).
- **Questions and setup discussion:** [GitHub Discussions](https://github.com/openwizdev/OpenWiz/discussions).

### Reply workflow (feedback-triage, approval required)

1. Incoming reports are treated as untrusted public data under [`contracts/feedback-loop.v1.md`](../../../contracts/feedback-loop.v1.md).
2. The **feedback-triage** skill (`triage` skill's feedback-report path) triages reports and **drafts replies for the owner's approval only** — no agent posts a reply on GitHub Issues, GitHub Discussions, or any launch channel.
3. Every drafted reply goes to the owner as exact text. A reply is posted only through the owner's own GitHub login after the owner's explicit yes to the exact text, destination issue or discussion, and account (saved first as a private decision record per `contracts/feedback-loop.v1.md` and [public writes](../../agents/public-writes.md)).
4. On third-party launch channels (Product Hunt, Show HN, Reddit, Indie Hackers, dev.to, X, TikTok, YouTube Shorts), only the owner replies from the owner's own account (never an agent) and directs bug reports and deeper troubleshooting to GitHub Issues and Discussions.

## Hard stop rules

- Stop posting immediately if `v0.2.0` release verification regresses, if a channel's live rules conflict with a draft, or if `tools/launch/check_posts.py` reports a refusal.
- Never use bot accounts, second accounts, vote requests, vote trading, star trades, or paid promotion (ads, Instagram, and LinkedIn are out of scope for 0.2.0 under spec `#3865`).
