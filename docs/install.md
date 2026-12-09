# Install zygo

zygo is one binary. It needs no administrator rights: the installers write to a directory in your home and never run `sudo`.

## macOS and Linux

```sh
curl -fsSL https://raw.githubusercontent.com/act101-ai/zygo/main/scripts/install.sh | sh
```

Pass flags after `sh -s --`:

- `--version <v>`: install that release (for example `v0.1.0`) instead of the latest.
- `--dry-run`: print the target, the two URLs, the install path and the code-navigation choice; download and write nothing.

Environment variables:

- `ZYGO_INSTALL_DIR`: install directory (default `$HOME/.local/bin`).
- `ZYGO_BASE_URL`: use a mirror of the release downloads (default `https://github.com/act101-ai/zygo/releases`).
- `ZYGO_TARGET`: force a target triple instead of detecting it.
- `ZYGO_ACT_LITE_INSTALLER`: URL of act-lite's installer (default `https://raw.githubusercontent.com/act101-ai/act-lite/main/install.sh`, or `install.ps1` on Windows).

The script does not edit a shell profile. If the install directory is not on `PATH`, it prints `add <dir> to PATH`.

## Windows

Tested on Windows 11 x64 (2026-11-20): the shell, the agent shims and Claude Code. OpenCode on Windows is not live-tested yet. Report what you find.

```powershell
irm https://raw.githubusercontent.com/act101-ai/zygo/main/scripts/install.ps1 | iex
```

zygo goes to `%LOCALAPPDATA%\zygo\bin\zygo.exe`. To pass parameters (`-Version v0.1.0`, `-DryRun`), save the script and run it: `pwsh install.ps1 -Version v0.1.0`. The same three environment variables apply. No registry value or `PATH` entry is changed.

## Code navigation

After zygo is installed, the installers prepare code navigation. They enable or disable no plugin: `zygo:act-lite` is on by default.

| Found on `PATH` | Result |
|---|---|
| act101's `act` (its `act --version` prints `act <version>`) | No act-lite program is installed. The installer prints `found act: zygo leaves act-lite out when the act101 plugin is installed` |
| `act-lite` | It is used; nothing is installed |
| neither | act-lite's own installer runs (its defaults and `ACT_LITE_*` variables apply) |

nektos/act, the GitHub Actions runner, is also named `act`. Its `act --version` prints `act version <version>`, so it does not count as act101's `act`.

zygo delivers no act101 plugin. A session gets act101 navigation only when the act101 plugin is installed by other means: add its marketplace with `zygo marketplace add`, or install it in Claude Code (`claude plugin install`). With the act101 plugin installed, `zygo:act-lite` is left out of the session, and the launch prints one line: `plugin zygo:act-lite: left out; <id> is the navigation plugin` for a plugin from a zygo marketplace, or `plugin zygo:act-lite: left out; act101 is installed in Claude Code` for a plugin that Claude Code holds itself. OpenCode has no plugins of its own, so only the first case applies there. The program `act` alone does not count: with no act101 plugin, the session keeps act-lite. A profile can switch act-lite off with its `plugins` map, for example `plugins = { "zygo:act-lite" = false }`.

On Windows, act-lite's installer adds its own directory to the user `PATH`.

## Output style

The style `structured-dialog` of the plugin `act101:structured-dialog` is the default output style of a Claude Code session. The first launch fetches the plugin. The plugin has code, so it needs one approval: before the approval, a launch with no terminal prints `plugin act101:structured-dialog: code needs approval; run zygo plugins approve act101:structured-dialog`, and the session gets no style. Run `zygo plugins approve act101:structured-dialog` one time, in a shell, to start the delivery. The installers do not approve the plugin.

- The default style needs a plugin with exactly one style that is not forced. When the default style plugin has more than one style, or its one style is forced (`force-for-plugin`), zygo selects no default style and prints no line about it; `zygo doctor` gives the reason. The plugin `structured-dialog` has one style, named `structured-dialog` (read from the file `output-styles/structured-dialog.md` of `act101-ai/structured-dialog` on 2026-12-08), and it is not forced.
- `output_style = "none"` in `[plugins]` or in a profile selects no style.
- `zygo plugins disable act101:structured-dialog` removes the plugin and its line.
- `output_style = "<marketplace>:<plugin>"` (a plugin with one style) or `"<marketplace>:<plugin>:<style>"` in `[plugins]` or in a profile selects another style; the profile value wins.
- `zygo doctor` gives the state of the selected style, and `zygo plugins list` marks it with ` (selected)`.

A launch in a terminal asks for the approval of a plugin that needs it, and the answer `y` delivers the plugin in that launch. The approval of `act101:structured-dialog` at a terminal holds for its later versions from the same repository. `zygo plugins approve act101:structured-dialog --yes` approves one version only. To stop the delivery, disable the plugin. To take the approval back, remove its row from `~/.local/share/zygo/approvals.toml`. A launch with no terminal, in print mode or in a workspace pane asks nothing and prints the command.

OpenCode has no output style: a launch whose config names a style prints one line, and the default style gives no line.

## Platforms

| Platform | Release asset |
|---|---|
| macOS, Apple silicon | `zygo-aarch64-apple-darwin` |
| macOS, Intel | `zygo-x86_64-apple-darwin` |
| Linux, ARM64 (static) | `zygo-aarch64-unknown-linux-musl` |
| Linux, x86-64 (static) | `zygo-x86_64-unknown-linux-musl` |
| Windows, x86-64 | `zygo-x86_64-pc-windows-msvc.exe` |
| Windows, ARM64 | `zygo-aarch64-pc-windows-msvc.exe` |

## Checksums

Each release holds a `SHA256SUMS` file (`<hex>  <asset>` per line) and a `VERSION` file. The installers and `zygo update` download `SHA256SUMS` and the asset, compare the SHA-256 digest, and write nothing when they differ.

## Update

```sh
zygo update              # install the latest release if it is newer
zygo update --check      # print whether an update exists; install nothing
zygo update --version v0.1.0
```

`zygo update` downloads both files from the tagged release, verifies the checksum, then replaces the running binary. On macOS and Linux the replace is one atomic rename. On Windows a running `.exe` cannot be renamed over, so the binary is renamed to `zygo.exe.old`, the new file is renamed in, and `.old` is deleted when possible; if the second rename fails, `.old` is renamed back.
