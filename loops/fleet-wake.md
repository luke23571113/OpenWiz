---
id: "fleet-wake"
name: "Fleet wake-up"
trigger: {"cron": "*/15 * * * *", "timezone": "UTC"}
thread: "new"
secrets: []
priority: 2
---
Check this project's active fleet and advance any ready work, reviews, or merges
according to its fleet settings. Edit this file to change the cadence, prompt,
or target host, or turn it off with `openwiz loop off fleet-wake`.
