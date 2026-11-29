# 0.2.0 launch-day runbook

Status: **draft**. Nothing here is posted, scheduled or uploaded, and no agent signs in to any platform.

Every 0.2.0 launch post lands on one weekday, stacked by the times below (all Pacific Time). Agents drafted every post file in this folder. Only the owner approves each one, posts it from the owner's own account and records its link. There is no bot account, no second account, no scheduling tool and no request for votes, upvotes or stars.

## 1. Before the first post: the release is published

No post goes out until every check here passes. If one fails, stop: nothing is posted that day.

1. **The release is published.** The GitHub release `v0.2.0` exists, is not a draft or a prerelease, and is the repository's Latest release. The redirect below must end in `/tag/v0.2.0`:

   ```sh no-run: needs network and the published 0.2.0 release
   gh release view v0.2.0 --repo openwizdev/OpenWiz --json isDraft,isPrerelease,url
   curl -sS --proto '=https' -o /dev/null -w '%{redirect_url}\n' https://github.com/openwizdev/OpenWiz/releases/latest
   ```

2. **The changelog has the 0.2.0 entry.** `CHANGELOG.md` on `main` carries the published 0.2.0 entry, and every claim in a post file is copied verbatim from it.
3. **The kit passes the checker** against that changelog with zero refusals: `python3 -I tools/launch/check_posts.py docs/launch/0.2.0 --changelog CHANGELOG.md`.
4. **The README is ready.** The README top and the release notes match the [README and star plan](github-trending.md), and its verification steps pass.
5. **Support is open.** GitHub Discussions is turned on for `openwizdev/OpenWiz` (it is off as of 2026-11-28), and the issue form works.
6. **The day is set.** Pick a weekday after the release is published. Set the date in every post file's `scheduled_pt` to that day, keeping the times below.

## 2. The schedule

Each post follows the same approval step. Only the owner does it:

- **A1. Read.** Read the whole post file: title, body, tagline, captions, media and links.
- **A2. Check the claims.** Every release claim appears verbatim in `CHANGELOG.md`'s 0.2.0 entry and in the file's `claims`.
- **A3. Check the channel.** Reread the channel's current rules, linked in the file's `review_notes` and in the [launch kit's channel rules](../README.md#channel-rules).
- **A4. Approve.** Edit anything that does not sound like you, then set `status = "approved"`.
- **A5. Post and record.** Post it yourself at its time, then set `status = "posted"` and `posted_link` to the published URL.

| Time (PT) | Post file | Channel | Approval step | Posted by |
| --- | --- | --- | --- | --- |
| 12:01 AM | `product-hunt.md` | Product Hunt | Approve A1–A5. Post the maker comment as soon as the launch is live. | The owner, from the owner's maker account |
| About 8:00 AM | `show-hn.md` | Show HN | Approve A1–A5. Write the title, the first comment and every reply yourself: Hacker News bars generated or AI-edited submissions and comments. | The owner |
| 9:00 AM | Every post file in `video/`, in the cut list's order | TikTok and YouTube Shorts | Approve A1–A5 for each file, one at a time. Check each cut's AI-content label. A file you do not approve is not posted. | The owner, through each platform's own app or upload page |
| 10:00 AM | `reddit.md` | Reddit: r/sideprojects at 10:00 AM, then r/ClaudeCode at 11:30 AM | Approve A1–A5 for each post. Check your own recent activity in each subreddit and its current rules, flair and frequency. | The owner, from the owner's own account |
| 10:15 AM | `indie-hackers.md` | Indie Hackers | Approve A1–A5. | The owner |
| 10:30 AM | `dev-to.md` | DEV (dev.to) | Approve A1–A5. Follow DEV's AI-assisted article disclosure. | The owner |
| 10:45 AM | `x.md` | X | Approve A1–A5. Post the parts as one thread. | The owner |

The 9 AM batch is defined by the folder, so it needs no cut named here: whatever post files `video/` holds on the day, in its cut list's order.

Keep the two Reddit posts at least ninety minutes apart. Never ask anyone to vote, upvote or star, and never trade or coordinate votes or stars.

## 3. After each post

- Stay for the discussion on Product Hunt, Show HN and Reddit, answering in your own words.
- Record each post's link and time in the launch-day ticket's evidence folder (`docs/evidence/3882/`, #3882).

## Support

Support goes to GitHub only: [GitHub issues](https://github.com/openwizdev/OpenWiz/issues) and [discussions](https://github.com/openwizdev/OpenWiz/discussions).

- When someone on a launch channel asks for help, point them to GitHub issues or discussions in your own words.
- The feedback-triage skill drafts a reply for each new GitHub issue and discussion. No reply is posted until the owner approves it, and the owner posts it from the owner's own account.
- No agent replies anywhere on the owner's or OpenWiz's behalf, on GitHub or on a launch channel.

## Not on this schedule

These files are not post files, so they have no slot here:

- [`github-trending.md`](github-trending.md): the README and real-user star plan, checked in step 1.
- [`authority/`](authority/): directory listings, awesome-list entries, a crosspost and GitHub settings from spec #3513. The owner submits those on their own timing, after the release is published.
