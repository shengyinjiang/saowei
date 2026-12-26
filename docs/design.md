[简体中文](设计.md)

# Saowei: Design

## The problem

Run several agents on one Mac and they can add several gigabytes a day: session scratch files, old program versions, update installers, conversation records, copies of your code. Ordinary cleanup apps don't recognize these folders, and it's easy to delete the wrong thing by hand.

Saowei answers three questions: what is taking up the space, what can be cleaned, and how much was added today.

## Four principles

1. **Report only the space you will really get back.** Cloned files on APFS look as if they take up space, but deleting them frees nothing. Saowei reads the private size of each file, and counts hard links only once.
2. **Leave anything in use alone.** If a program has it open, it changed recently, or its app is still running, it isn't cleaned. When Saowei can't tell, it assumes the item is in use. There is one exception: dependencies, caches and build output can be rebuilt, so you can check them by hand in a project you are using when you need the space. They are never selected by default, and daily cleaning skips them.
3. **Save your work first.** Temporary folders that hold reports, videos, documents, design files or archives aren't selected by default. You can copy those files to `~/Saowei Archive` before cleaning. Every copy is verified byte by byte, and if one fails, the folder isn't cleaned.
4. **Everything cleaned can be recovered, and everything touched is logged.** Cleaning doesn't delete right away. Items go to the holding area first, and one click puts them back. Every clean, put-back and delete is recorded in the cleaning log. If the log can't be written, nothing is touched.

## Levels

| Level | What qualifies | Selected by default | How it is cleaned |
|---|---|---|---|
| Safe | Rebuilt automatically, or known to be useless | Yes | Held for 3 days in the holding area, then deleted |
| Review | May still be useful, such as old conversations, images and copies of code | No | Stays in the holding area until you empty it |
| Listed only | Deleting it would break something, or it is your data | Can't be selected | Never cleaned |

Git worktrees are the exception: `git worktree remove` removes the folder and keeps the branch, without going through the holding area.

If you need the space right away, you can choose to delete immediately and skip the 3 days.

Expired items aren't deleted on the dot. They are deleted when you open Saowei and it scans, or when daily cleaning runs. If daily cleaning is off and you never open Saowei, expired items keep taking up space.

## Daily cleaning

Daily cleaning is off by default, and you can only turn it on after cleaning once by hand. It then runs at 12:30 every day as a macOS scheduled job, so Saowei doesn't need to be open. It first deletes items whose holding period is over, then moves Safe items into the holding area, and sends a notification when it's done. Review items are never touched automatically. If a single run would clean more than 20 GB, it holds off and asks you to take a look first.

## Safety checks

Everything is checked once during the scan, and each item is checked again just before it is touched. An item that fails any of these checks is skipped:

- The path must be inside the folder named by the rule, and can't be that folder itself.
- The path can't go through a symbolic link. For links inside a folder, only the link is deleted, never what it points to.
- A fixed list of protected places can't be deleted even if a rule is wrong: keys, sign-in data, agent settings, skills and memory, Desktop, Documents, Downloads and more. One exception: projects and auto-created agent workspaces inside Desktop, Documents and Downloads can be cleaned. The three folders themselves can't be touched.
- No program has it open, and no running program's launch command mentions it.
- Nothing in it has changed since the scan.
- Old program versions: Saowei first finds out which version is in use. If it can't, it cleans none of them. Lingma has no way to tell which version is in use, so only its newest version is kept.
- Worktrees: any with uncommitted changes, files that exist only there and aren't in Git (including build output in `dist`, `build` or `out`), or commits that are on no branch are left alone. Removing a worktree skips the holding area and can't be undone, so anything that couldn't be recovered blocks it.

The interface can only pass item IDs to the core, never paths.

## Something to see right away

- **The last results come first.** What was last sent to the interface is kept in the `上次结果` folder and shown on launch, while a new scan runs in the background. The Clean button stays off until it finishes, so nothing is cleaned based on old results. Results from another version aren't used.
- **The Apps page doesn't wait for the scan.** It has its own thread. Both sides take the same lock before touching files.
- **Settings take effect right away.** They have their own thread and don't wait for a scan. The reasons something can't be cleaned are kept in both languages, so changing the language needs no new scan.
- **Scanning has to be quick.** `getattrlistbulk` asks macOS about a whole folder at once. Each folder is measured only once. `git ls-files` finds folders that aren't in Git, not `git status`. At most 4 threads run, because more get in each other's way.

## Updating

Click Update and Saowei downloads the new version, replaces itself and reopens.

- **The download is checked first.** The checksum must match the one GitHub gives, the signature must be intact, and it must really be Saowei in that version. Otherwise nothing is installed.
- **The swap is a single step.** The new version is placed next to the app, then `renamex_np` exchanges the two at once, so a power cut can't leave you with neither. If anything fails before that, the current app is unchanged and you can open the download page instead.
- **Automatic updates are off by default.** Once turned on in Settings, Saowei checks GitHub at most once a day, downloads and checks a new version in the background, and swaps it in when you quit. The next launch says so. It doesn't swap if cleaning is running, the download isn't finished or the switch has been turned off.
- **It doesn't interrupt cleaning.** Updating takes the same lock as cleaning.
- **One layer is missing.** Without an Apple Developer ID, the checksum and the installer both come from GitHub, so this is as trustworthy as downloading from the releases page yourself.

## Uninstalling apps

- **What is listed:** apps in `/Applications` and `~/Applications`. Apple's own apps and Saowei aren't listed.
- **How leftovers are found:** only places with solid evidence, never similar names: the app's bundle ID (such as `com.example.app`), the IDs of components it ships from the same group, its exact name, `vendor/name` (such as `Google/Chrome`), `name-updater`, and a hand-checked list (`KNOWN` in `apps.rs`). Places that match two apps, and shared folders such as `Google` or `Microsoft`, are left out.
- **How it is removed:** every part has its own checkbox. Checked parts move to the holding area and stay until you empty it, because they may hold your data. Everything is looked up and checked again first. Nothing is touched if the app is running, if that can't be checked, or if you chose to never clean it.
- **Apps that need a password:** they show a lock. macOS asks for an administrator password once for all of them, and Saowei never sees it. The permission is used for one thing only: making you the owner of those apps. Moving, putting back and deleting then work as usual. An app you put back stays yours.
- **What can't be read:** macOS protects the data of some apps, and it can't be read without Full Disk Access. The page says how many apps are affected, and a click takes you to the setting. Everything else works without it.
- **What it can't do:** data shared by several apps in `Group Containers` isn't listed.

## Projects

Agents don't leave clutter only in hidden folders. More of it is in the projects they have worked on.

- **Where to look:** Saowei reads the agents' own records (Claude Code's project list, Codex's settings and conversations, and the workspace lists in Cursor and Antigravity) and looks only in those folders, instead of searching the whole disk.
- **What to look for:** abandoned Git worktrees, workspaces auto-created for a single conversation, dependencies and build caches, test screenshots and reports, build output, and large folders that the project keeps out of Git through `.gitignore`.
- **What counts as abandoned:** both the whole project and the folder itself have to be idle for long enough. If the project is still in use, nothing inside it is selected by default, and only what can be rebuilt can be checked by hand. A change in one of the project's worktrees or submodules also counts as the project being in use, and so does a folder that can't be read. Worktrees and auto-created workspaces are judged on their own.
- **Avoiding mistakes:** if even one file inside is tracked by Git, the folder is treated as part of the project. Common names such as `node_modules`, `target`, `dist` and `build` also need the matching project file next to them. A Python virtual environment needs a dependency manifest, and one without it isn't listed at all. Dedicated names such as `.next`, `__pycache__` and `.playwright-mcp` are matched by name alone.

## Open source projects we learned from

We borrowed ideas only and used none of their code.

| Project | What we borrowed |
|---|---|
| [Mole](https://github.com/tw93/Mole) | Leave recently used projects unselected, and skip anything that can't be proven safe |
| [kondo](https://github.com/tbillington/kondo) | Identify the project type first, then look for the build folders that go with it |
| [npkill](https://github.com/voidcosmos/npkill) | Show how long each project has gone untouched |

## Code layout

```
crates/core   The core: rules, scanning, cleaning, holding area, growth history
  rules/rules.toml   Cleaning rules, kept separate from the code
crates/cli    The saowei command-line tool
crates/app    The desktop app: Rust plus the WebKit built into macOS
  ui/                The interface (HTML, CSS and JS, compiled into the app)
assets        Icon
scripts       Packaging, icon rendering, demo data
```

Saowei keeps its own data in `~/Library/Application Support/Saowei`: the holding area, the cleaning log and the growth history.

**Why the interface uses the system WebKit:** there is no browser engine to bundle, so the app is only a few megabytes, and Chinese fonts, dark mode and accessibility all come from macOS. Every page is compiled into the app, and opening external web pages is blocked.

## Interface

Colors, sizes, wording and dialog rules live in [DESIGN.md](../DESIGN.md) (in Chinese), and the app reads the values from there when it is built. This section explains the reasons.

Saowei is Mac-only, so it follows Apple's own design.

- **Icons instead of words.** Content types, states and actions are icons. Hover over one, or select it with the keyboard, to see its name and an explanation. The sidebar has only five entries, each with its name below the icon. Text is kept for what you really need to read: paths, sizes, and how long something has been untouched.
- **Solid icons.** Each is a solid shape with cutouts rather than a thin outline, the same approach as the macOS battery icon. The icons come from Phosphor (MIT license).
- **System colors and materials.** The accent color follows the one chosen in System Settings. The sidebar is a solid light gray (dark gray in dark mode), because Saowei often sits on top of other windows and a translucent one would show their colors. Checkboxes, buttons and dialogs are styled like system controls, and light and dark mode follow the system.
- **One list, two actions.** Checking a row means it will be cleaned, and clicking a row opens it. There is nothing else to learn. Each category is a row. The projects an agent worked in are one of those rows too: open it to see the projects, and open a project to see what can be cleaned inside. Things that can't be cleaned have no checkbox, and a small icon explains why. An earlier version had a row of tiles above a list, so people had to choose twice and couldn't tell which choice counted.
- **You can tell what's clickable.** The pointer turns into a hand, and controls respond to both hover and press. Animation is limited to a few places: the number counts up after a scan, the main button gently pulses, lists unfold, and a checkmark is drawn when cleaning finishes. These use the animation built into the system's browser engine, without Lottie, and all of them are off when Reduce Motion is on in macOS.
- **The sidebar has one dimension: what to clean.** Overview, Apps and Agent, with Held and Settings at the bottom. An earlier version lined up usage, projects, every agent and the log side by side. They were different kinds of things and hard to understand. Now the Agent page has one row per agent, plus one each for projects and shared caches. Click a row for details. Held shows only what can still be put back. The cleaning log opens from Settings, one row per operation. The cleaning list is in the Saowei menu.
- **The overview has just one number and one button.** Below them it shows how much of that comes from agents and how much from projects. Click either one to go there. Below that is a button to scan again. Language, appearance, daily cleaning and the update check are in Settings.

## Languages

Simplified Chinese and English. Saowei follows the system language by default. You can choose one yourself in Settings (Follow macOS, 简体中文, English) or with a command such as `saowei lang zh`. The choice is stored in Saowei's data folder and shared by the app, the command-line tool and daily cleaning. Set `SAOWEI_LANG=zh` or `SAOWEI_LANG=en` to override it temporarily.

- The Chinese and English for each message sit side by side in the code, so you can't change one and miss the other: `tr!("中文", "English")` in Rust and `L('中文', 'English')` in the interface.
- Every rule in `rules.toml` has `name_en`, `why_en` and `effect_en`, and tests make sure none are missing.
- Records on disk store the rule ID and the name at the time. When shown, the name is looked up by ID in the current language, so old records switch along with the language. If the rule no longer exists, the stored name is used.
- The English name is Saowei for now. To change it, search the whole repository for `Saowei`: it appears in the packaging script, in `i18n::pick("扫尾", "Saowei")`, in the interface file, in the command-line help and in the archive folder name.

## App icon

A solid white circle on a blue gradient, with a single sweeping stroke cut out of it. The name 扫尾 (sǎo wěi) means sweeping up what's left at the end. Like the icons in the interface, it is a solid shape with a cutout. The source file is `assets/icon.svg`, which is rendered at every size during packaging.
