# Changelog

All notable changes to Saowei are recorded here.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions are dates: `26.1225.1` is the first release on December 25, 2026.

## [Unreleased]

## [26.1231.1] - 2026-12-31

### Fixed

- The number on the Overview page now matches what gets cleaned. Items that became cleanable since the last time you opened Saowei were counted but not selected.
- Items that turn out to hold your work since the last scan are no longer left selected.

## [26.1226.3] - 2026-12-26

### Added

- Automatic updates, a switch in Settings that is off by default. Saowei checks GitHub once a day, downloads a new version in the background and installs it when you quit.

## [26.1226.2] - 2026-12-26

### Changed

- Updating takes one click. Saowei downloads the new version, checks it, replaces itself and reopens. There is no installer to open.

## [26.1226.1] - 2026-12-26

### Changed

- The Held page shows only items that can still be put back. The cleaning log moved to Settings, with one row for each time you clean, put back or delete.

## [26.1225.6] - 2026-12-25

### Fixed

- The total inside an agent's page now matches the one in the list. The app itself and other data that Saowei doesn't clean have their own rows.

## [26.1225.5] - 2026-12-25

### Fixed

- Text is no longer cut off when scrolling the result of a cleaning. The totals stay in place, items that weren't cleaned are grouped by reason in their own list, and the window keeps its size.

## [26.1225.4] - 2026-12-25

### Fixed

- Changing the language or appearance takes effect right away, even during a scan, and changing the language no longer starts a new scan. The menu bar follows the new language too.

## [26.1225.3] - 2026-12-25

### Added

- Uninstall apps: see every app, how much it takes and when you last used it. Open a row to see its data, caches, logs and settings, and check what to remove. Everything goes to the holding area first and can be put back. Apps that need an administrator password are supported too. When macOS doesn't let Saowei read an app's data, the page says so and takes you to the setting.
- Appearance in Settings: follow macOS, light or dark.
- Check for updates, in Settings and in the Saowei menu. Saowei goes online only when you click it.

### Changed

- Saowei opens with the last results right away and updates them in the background. Scanning is also more than twice as fast, and the Apps page no longer waits for it.
- The button on the Apps page says whether it uninstalls or only clears data.
- A simpler sidebar: Overview, Apps and Agent, with Held and Settings at the bottom. Every agent, your projects and shared caches are rows on the Agent page. The log is on the Held page, and the cleaning list is in the Saowei menu.
- Language and daily cleaning moved from the overview to Settings.
- Saowei no longer shows whether an app is open.
- Colors, text sizes, corners and shadows now come from `DESIGN.md`. Edit its tables to change how Saowei looks.

## [26.1225.2] - 2026-12-25

### Added

- Usage page: how much each agent takes in total, split into the app, its data, and what can be cleaned. Check an agent to clean its Safe items right there, and the numbers update afterwards.
- When something new is already at the original place, a held item can be saved to another folder instead. Nothing is overwritten. Also `saowei stash restore <id> <folder>`.
- Cleaning shows its progress: how many items are done, how much is cleaned, and what is being cleaned right now.
- Sort any list and the Usage page by size or by time. Click again to reverse.
- Saowei tells you when folders couldn't be scanned for lack of permission, and how to allow it.
- Never clean this: click the shield on a project or an item, and neither you nor daily cleaning will touch it.
- The Saowei menu has the version, the license, Export Skill, and Copy Skill Install Prompt.
- Ask an agent: copy the prompt, paste it to Claude Code or Codex, and it installs the Saowei skill and suggests what to clean. New commands `saowei advise` (read-only list) and `saowei skill`.

### Changed

- Dependencies, caches and build output in projects you are using can now be checked by hand when you need the space. They are never selected by default, and daily cleaning skips them.
- Every row shows both what can be cleaned and its total size, and the numbers at the top are the sum of the rows. Projects an agent worked in have their own section and no longer count toward the agent.
- Much less text: instructions that repeat what a checkbox or button already shows are gone, and tooltips are shorter.
- Rows that can't be cleaned right now say why in words.
- The sidebar is solid instead of translucent.
- `clean --yes` and `stash empty --yes` only work when a person runs them in a terminal. `saowei auto` only works when daily cleaning is on.
- The command-line preview says when a worktree will be removed instead of held.

### Fixed

- Dependencies are no longer cleaned when the project's code changed after the scan.
- Design files, archives, and images with a Chinese or descriptive name now count as your work, so their folder is not selected by default.
- The cleaning window keeps the same size and position from confirmation to result, and its text is shorter.
- Lingma shows its own logo instead of a generic code icon.

## [26.1225.1] - 2026-12-25

### Changed

- Versions are now dates (year, month and day, release of the day).
- Agent and project pages are one list: check a row to clean it, click a row to open it. The tiles above the list are gone.
- The confirmation window follows the "delete right away" checkbox, and buttons say that nothing is cleaned until you confirm.

## [0.1.0] - 2026-12-25

The first version.

### Added

- Scanning for data left by Claude, Codex, Antigravity, WorkBuddy, Doubao, Cursor, Lingma and ego lite, plus the developer caches they share: 57 rules in 10 groups, kept in a separate rule file.
- Three levels: Safe, Review and Listed only.
- Projects: finds the folders agents worked in from the agents' own records, then lists abandoned Git worktrees, auto-created workspaces, dependencies and build output in idle projects, test leftovers and large folders not in Git.
- Sizes that show the space you will really get back, with APFS clones and hard links accounted for.
- Safety checks during the scan and again before cleaning: files in use, recent changes, running apps, symbolic links and a fixed list of protected places.
- Holding area: Safe items are held for 3 days and Review items until you empty it. Items can be put back.
- Rescue: copies reports, videos and documents to an archive folder and compares them byte by byte before cleaning.
- Cleaning log of every item cleaned, put back or deleted. If the log can't be written, nothing is touched.
- Growth record: what each agent added since about a day ago.
- Daily cleaning of Safe items through a macOS schedule. Off by default, and available only after cleaning once by hand.
- Mac app with a sidebar, solid icons, the system accent color, and light and dark appearance.
- Command-line tool `saowei` with `scan`, `clean`, `stash`, `log`, `auto`, `growth`, `rules` and `lang`.
- Simplified Chinese and English throughout. Follows the system language, or can be set in the app or with `saowei lang`.
- `scripts/demo-data.sh`, which creates made-up data for trying Saowei without touching real files.
- About window with the version and release date.
- Installer: a `.dmg` for Apple silicon and Intel Macs, built and published to Releases when a version tag is pushed.
- MIT License and contributor documents.
