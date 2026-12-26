# Saowei

**English** | [简体中文](README.zh-CN.md)

Cleans up what AI agents leave behind on your Mac, and uninstalls apps you no longer use together with the files they left.

**[Download the latest version](https://github.com/shengyinjiang/saowei/releases/latest)** for macOS 14.5 or later, on Apple silicon and Intel

| What you can free up | Uninstall apps |
|:---:|:---:|
| <img src="docs/images/en-overview.png" alt="What you can free up"> | <img src="docs/images/en-apps.png" alt="Uninstall apps"> |
| **Which agent takes the most** | **Confirm before cleaning** |
| <img src="docs/images/en-agent.png" alt="Which agent takes the most"> | <img src="docs/images/en-clean.png" alt="Confirm before cleaning"> |

<sub>The screenshots show demo data.</sub>

## Install

1. [Download](https://github.com/shengyinjiang/saowei/releases/latest) `Saowei-<version>.dmg`, open it, and drag Saowei into Applications.
2. macOS blocks the first launch. Open System Settings → Privacy & Security and click Open Anyway. You only do this once.

> This is an early release. It isn't signed with an Apple developer certificate and has only been used on the author's own Mac. Keep a backup of anything you can't lose.

## What it covers

Claude, Codex, Antigravity, WorkBuddy, Doubao, Cursor, Lingma, ego lite, and the projects they worked in.

<details>
<summary><b>What it finds for each agent</b></summary>

| Agent | Examples of what it finds |
|---|---|
| Claude (command line and desktop) | Session scratch folders, old versions, MCP logs, caches, old conversations |
| Codex | Plugin install leftovers, old background service versions, generated images, old conversations |
| Antigravity (agy) | Editor caches, update installers, the full backup made before an upgrade |
| WorkBuddy | Update leftovers, backups of the old version, logs |
| Doubao | Update installers, logs, caches |
| Cursor | Editor caches, logs, old command-line versions |
| Lingma | Old versions, temporary files, code indexes |
| ego lite | Browser caches |
| Projects the agents worked in | Abandoned Git worktrees, project dependencies and build output, test screenshots, large folders not in Git |
| Shared developer caches | npm, npx, Bun and pip downloads |

Saowei finds your projects by reading the agents' own records. It doesn't search the whole disk.

Every rule is in [`rules.toml`](crates/core/rules/rules.toml). For a readable version, see the [cleaning list](docs/rules.md).

</details>

## Safety

- **You can put things back.** Cleaned items go to a holding area first. Safe items stay for 3 days, Review items until you empty it.
- **It leaves alone what is in use.** Open files, recent changes, and apps that are still running are skipped.
- **Uninstalled apps can be put back.** They stay in the holding area until you empty it.
- **It rescues your work first.** Scratch folders with reports, videos or documents aren't selected by default.
- **No data is collected.** Saowei connects to GitHub only when you click Check for updates or Update. If you turn on Automatic updates, which is off by default, it also checks once a day.

Some things can't be put back: removed Git worktrees (the branch stays), and anything you choose to delete right away.

<details>
<summary><b>Safety checks in detail</b></summary>

1. **Only report space you will really get back.** APFS clones look large but free nothing when deleted. Saowei reads how much space each file holds on its own, and counts hard links once.
2. **Leave alone what is in use.** Anything a program has open, anything changed recently, and anything whose app is still running is skipped. If Saowei can't tell, it treats the item as in use. There is one exception: dependencies, caches and build output can be rebuilt, so you can check them by hand in a project you are using when you need the space. They are never selected by default, and daily cleaning skips them.
3. **Rescue your work first.** Scratch folders that hold reports, videos, documents, design files or archives aren't selected by default. Saowei can copy those files to `~/Saowei Archive` first and compare them byte by byte. If the copy fails, the folder isn't cleaned.
4. **What you clean can be put back, and everything is logged.** Cleaned items move to a holding area instead of being deleted. If the log can't be written, nothing is touched.

The Agent page shows how much each agent takes in total and how much of that can be cleaned now. Check one to clean its Safe items right there, or click it for details.

When you put something back and its original place already has something new, nothing is overwritten. You can save it to another folder instead.

Every list can be sorted by size or by time. Click again to reverse.

When folders couldn't be scanned for lack of permission, the Overview page says how many. Click it to see where and how to allow it.

To keep a project for good, click the shield to its right. Neither you nor daily cleaning will touch it. Click again to undo.

Three cases can't be undone from the holding area:

- **Git worktrees** are removed with `git worktree remove`. The branch stays, so you can check it out again. Worktrees with uncommitted changes, files that exist only there, or commits on no branch are skipped.
- **"Delete now"** in the app, or `--now` on the command line, skips the 3-day hold.
- Items whose hold has expired, and items you empty from the holding area yourself, are gone.

Every item is checked during the scan and again just before cleaning. A fixed list of protected places, including keys, sign-ins, agent settings, skills and memory, can't be deleted even if a rule is wrong.

</details>

<details>
<summary><b>Three levels</b></summary>

| Level | Meaning | Selected by default | When cleaned |
|---|---|---|---|
| **Safe** | Rebuilt automatically, or known to be useless | Yes | Held for 3 days, then deleted |
| **Review** | May still be useful, such as old conversations or images | No | Held until you empty the holding area |
| **Listed only** | Deleting it breaks something, or it is your data | Can't be selected | Never cleaned |

Items in the holding area still take up disk space until they are deleted. Expired items are deleted the next time you scan in the app or when daily cleaning runs.

</details>

<details>
<summary><b>Privacy</b></summary>

Saowei collects no data. It goes online only when you click Check for updates or Update, or if you turn on Automatic updates (off by default), to read the latest version number from GitHub and download the new version. Its holding area, cleaning log, usage history and settings stay on your Mac, in `~/Library/Application Support/Saowei`.

To find projects and check what is in use, it reads the agents' local records, the list of running programs and the files they have open. None of this leaves your Mac.

</details>

## More

<details>
<summary><b>Ask an agent</b></summary>

Not sure what to clean? In the menu bar, choose Saowei → Copy Skill Install Prompt, and paste it to Claude Code or Codex. It installs the Saowei skill, takes a look, and tells you what it suggests cleaning and keeping. After that, just ask it to check what can be cleaned with Saowei.

To place the skill file yourself, choose Export Skill… instead.

- It only suggests. You still do the cleaning in Saowei. Refusing `--yes` prevents mistakes, but it can't hold back an agent that is free to run any command, so don't let it skip permission prompts.
- Saowei itself never goes online. The agent does read folder names, and those go to the AI service behind it.

</details>

<details>
<summary><b>Daily cleaning</b></summary>

Daily cleaning is off by default, and you can only turn it on in Settings after cleaning once by hand. It runs at 12:30, deletes expired items, moves Safe items to the holding area, and sends a notification. It never touches Review items. If more than 20G would be cleaned at once, it stops and asks you to look first.

</details>

<details>
<summary><b>Command line</b></summary>

Nothing is cleaned unless you add `--yes`.

```bash
saowei scan                      # See what is there. --all lists every item, --json prints JSON
saowei clean                     # Preview what would be cleaned
saowei clean --yes               # Clean the Safe items and hold them for 3 days
saowei clean --agent claude      # Preview one agent
saowei clean --rule codex-image  # Preview one rule. Review items must be named this way
saowei stash                     # Show the holding area
saowei stash restore <id>        # Put an item back
saowei stash empty --yes         # Empty the holding area. This can't be undone
saowei log                       # What was touched, and when
saowei growth                    # What each agent added since about a day ago
saowei rules                     # List every rule
saowei advise                    # A read-only list for agents
saowei skill                     # The skill that tells agents how to use Saowei
```

Two more options for `clean`:

- `--rescue` copies reports, videos and other work to `~/Saowei Archive` first.
- `--now` deletes Safe items right away instead of holding them.

`--yes` only works when you run it in a terminal. Agents and scripts are refused. `saowei auto` is the command the daily schedule runs, and it only works when daily cleaning is on.

</details>

<details>
<summary><b>Language</b></summary>

Saowei follows the system language. You can choose another one in Settings or on the command line:

```bash
saowei lang         # Show the current setting
saowei lang en      # English
saowei lang zh      # Simplified Chinese
saowei lang system  # Follow macOS
```

To switch for a single command, set `SAOWEI_LANG` to `en` or `zh`.

</details>

<a id="build"></a>

<details>
<summary><b>Build it yourself</b></summary>

You need:

- Rust 1.92 or later
- Apple's command-line tools (`xcode-select --install`). The full Xcode isn't needed.

```bash
scripts/package.sh
```

This creates `dist/扫尾.app`. Open it from Finder. It shows up as Saowei when your Mac is in English.

The command-line tool is inside the app, at `dist/扫尾.app/Contents/MacOS/saowei`. The examples below assume `saowei` is on your `PATH`.

</details>

## Documentation

- [Design rules](DESIGN.md) (Chinese): colors, sizes and wording. Read this before changing the interface
- [Design](docs/design.md): levels, safety checks, code structure, interface
- [Roadmap](docs/roadmap.md): what is done and what may come next
- [Cleaning list](docs/rules.md): what is cleaned for each agent, generated from the rules

See the [changelog](CHANGELOG.md) for what has changed.

## Contributing

Bug reports and new rules are welcome. Start with [CONTRIBUTING.md](CONTRIBUTING.md). Report security problems privately, as described in [SECURITY.md](SECURITY.md).

## License

Saowei is released under the [MIT License](LICENSE). The interface icons come from [Phosphor Icons](https://phosphoricons.com), also under the MIT License: see [`assets/PHOSPHOR-LICENSE`](assets/PHOSPHOR-LICENSE). The Lingma logo belongs to Alibaba Cloud and is only used to identify that product.

Saowei is an independent project. It isn't affiliated with the makers of the agents it supports.
