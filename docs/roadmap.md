[简体中文](规划.md)

# Saowei: Roadmap

## Now: safe to use

- Scanning, cleaning, the holding area, putting things back, archiving your work, and growth history
- Projects: finds the folders agents have worked in from the agents' own records, then cleans up abandoned worktrees, auto-created workspaces, dependencies in idle projects, and test output
- 57 rules in 10 groups
- A cleaning log; even Safe items are held for 3 days first
- Uninstalling apps together with their data, caches, logs and settings, all of which can be put back
- Daily cleaning (off by default)
- A desktop app and a command-line tool, in Simplified Chinese and English

## Next: nothing to keep an eye on

- A menu bar icon that shows how much space was used today and alerts you when it passes a limit you set
- A growth chart, so you can see which day, and which agent, caused a jump

## Later: less clutter in the first place

- A `keep/` folder convention: agents put the results worth keeping there, and Saowei never cleans it
- A `.run.json` note for each batch of tasks: who generated it, which files are your work, and when it can be cleaned
- Ready-made instructions to paste into the global instructions for Claude Code and Codex

## To be decided

- Updating rules online, without waiting for a new release
- Writing your own rules
- Distributing it to other people: this needs an Apple Developer account (US$99 a year). The first step is a signed and notarized build, offered as a download with every feature intact
- Releasing on the Mac App Store: the store requires apps to run in a sandbox, where they can't freely read other apps' data or inspect other processes. You would have to grant access folder by folder, and the "in use by a program" check would need a different approach, so it would do less than it does now

## Not planned

- Cleaning anything that isn't agent data, such as system files, browsers or WeChat
- Quitting apps or restarting the Mac for you
- Uploading any data
