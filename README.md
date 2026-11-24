# zellij-session-sidebar

A [Zellij](https://zellij.dev) plugin that lists **all your sessions** with the state of the
**agents** running in them — so you can see which session needs you and jump there in one key.

```
 ● blog          ▶2      ← current session, 2 agents working
   frontend      !       ← an agent needs you (e.g. a permission prompt)
 › tools         ✓       ← selected; an agent finished
   research      ·       ← nothing going on
   old-thing     exited  ← resurrectable session (dimmed)
```

`Tab` on a session lists its agents; `Enter` on an agent jumps to that session **and** focuses that
agent's pane, whatever tab it is in:

```
 ● blog          ▶2
     ▶ Fix the flaky CI jobs   40s
     ▶ refactor auth            3m
     · Review the PR diff
```

Requires **Zellij 0.46** or newer.

## How agents are detected

Everything comes from Zellij's own attention tracking — no hooks or scripts:

- Programs that report their state with Zellij's `OSC 7501` sequence (Claude Code does, and so
  do several other agent CLIs) show up as agents with `working`, `needs you` (with the reason, eg.
  `permission`), `done` or `idle`.
- Any other pane appears when Zellij flags it: a failed command, a bell or notification asking
  for you.
- `✓ done` clears once you have seen the pane, the same way Zellij's inbox does.
- With attention tracking turned off (`attention { enabled false; }`) the panel still lists
  your sessions and says `attention is off`.

Badges, most urgent first: `!` needs you · `✗` failed · `▶` working (`▶2` = two agents) ·
`✓` done · `·` idle.

## Install

Download `zellij-session-sidebar.wasm` from the
[latest release](https://github.com/justlstn/zellij-session-sidebar/releases/latest) into your Zellij
plugins folder — that's the whole install:

```sh
mkdir -p ~/.config/zellij/plugins && \
  curl -L "https://github.com/justlstn/zellij-session-sidebar/releases/latest/download/zellij-session-sidebar.wasm" \
  -o ~/.config/zellij/plugins/zellij-session-sidebar.wasm
```

Or build it yourself:

```sh
cargo build --release --target wasm32-wasip1
cp target/wasm32-wasip1/release/zellij-session-sidebar.wasm ~/.config/zellij/plugins/
```

On first start the plugin asks for two permissions: reading Zellij state and changing it
(to switch sessions and focus panes).

## Setup

Nothing to add to your layout. In `config.kdl`, register the plugin and bind a key to toggle it:

```kdl
plugins {
    session-sidebar location="file:~/.config/zellij/plugins/zellij-session-sidebar.wasm"
}
keybinds {
    shared_except "locked" {
        bind "Alt e" { MessagePlugin "session-sidebar" { name "toggle"; floating true; }; }
    }
}
```

The panel floats over your panes at the right edge, full height. The toggle key opens and
focuses it, or closes it when it is focused. It closes after you jump (unless `keep_open`) or
press `Esc`.

Why no always-visible sidebar? Zellij has no pane type for one: a pane in your layout can be
closed, split and focused like any other, and cannot be put back where the layout had it.

## Keys (while the sidebar is focused)

| Key | Action |
|---|---|
| `↑` `↓` / `k` `j` | Move |
| `Tab` | Show / hide a session's agents |
| `Enter` | Session: switch to it. Agent: switch and focus its pane |
| `Esc` | Close |
| click, wheel | Same as `Enter`; move |

Sessions with an agent that needs you are expanded automatically.

## Configuration

Options go in the plugin's block in `config.kdl`:

```kdl
plugins {
    session-sidebar location="file:~/.config/zellij/plugins/zellij-session-sidebar.wasm" {
        width 30
        border true
        title "sessions"
        keep_open true
        keep_focus false
    }
}
```

| Key | Default | Meaning |
|---|---|---|
| `width` | `22` | Panel width in columns |
| `side` | `right` | `left` or `right` |
| `show_exited` | `true` | List resurrectable sessions |
| `border` | `false` | Draw a frame around the panel (it takes two of the `width` columns) |
| `keep_open` | `false` | Keep the panel open after jumping to a session or agent |
| `keep_focus` | `false` | With `keep_open`: keep focus on the panel instead of your panes |
| `title` | `sessions` | Title in the frame; `""` leaves only a small gap (Zellij always draws one) |

What happens after `Enter` (or a click) jumps:

| `keep_open` | `keep_focus` | The panel… |
|---|---|---|
| `false` | any | closes before the jump |
| `true` | `false` | stays open; focus goes to the agent's pane, or to the pane you used last |
| `true` | `true` | stays open and keeps focus, so you can keep moving through the list |

When you jump to another session, the panel opens there only if it is already running in
that session. Otherwise it stays closed until you press the toggle key.

## Development

```sh
cargo test                                         # unit tests (host)
cargo build --release --target wasm32-wasip1       # plugin
# from the repo root; dev/layout.kdl shows how to open a build from target/
zellij attach --create-background sidebar-dev options --default-layout $PWD/dev/layout.kdl
```

## Releasing

Bump `version` in `Cargo.toml`, commit, then push a matching tag:

```sh
git tag v0.1.0 && git push origin v0.1.0
```

The release workflow tests, builds and attaches `zellij-session-sidebar.wasm` to a GitHub release.

## License

MIT
