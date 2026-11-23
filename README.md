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

Pick a mode. Both use a `toggle` message, sent by a key of your choice.

### Floating (default) — opens on demand

Nothing to add to your layout. In `config.kdl`:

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

The panel appears at the right edge, full height. It closes after you jump or press `Esc`.

Known limitation: the floating panel belongs to the tab where it was first opened, so toggling it
from another tab may switch you back to that tab.

### Docked — always on screen

Add the plugin with `mode "docked"`, put a pane for it in your layout (in the
`default_tab_template`, or at the top level of a layout without tabs, so every tab has it), and
bind the toggle:

```kdl
// config.kdl
plugins {
    session-sidebar location="file:~/.config/zellij/plugins/zellij-session-sidebar.wasm" {
        mode "docked"
        // close_on_jump true   // close the sidebar after jumping to a session or agent
    }
}
keybinds {
    shared_except "locked" {
        bind "Alt e" { MessagePlugin "session-sidebar" { name "toggle"; }; }
    }
}
```

```kdl
// layout
pane split_direction="vertical" {
    pane
    pane size=22 borderless=true {
        plugin location="session-sidebar"
    }
}
```

The toggle key: closed → open and focus; open → focus; focused → close. `Esc` hands focus back
to your panes and leaves the sidebar open. Open/closed is shared by all sessions, so it stays the
same when you switch. Set `close_on_jump true` to have it close after every jump instead, like
the floating panel.

The sidebar stays out of the way of your panes: closing a tab's last pane still closes the tab
(and the session, if it was the last tab), and a new pane opened while the sidebar is focused
opens floating instead of splitting the narrow sidebar column.

## Keys (while the sidebar is focused)

| Key | Action |
|---|---|
| `↑` `↓` / `k` `j` | Move |
| `Tab` | Show / hide a session's agents |
| `Enter` | Session: switch to it. Agent: switch and focus its pane |
| `Esc` | Docked: give focus back. Floating: close |
| click, wheel | Same as `Enter`; move |

Sessions with an agent that needs you are expanded automatically.

## Configuration

| Key | Default | Meaning |
|---|---|---|
| `mode` | `floating` | `floating` or `docked` |
| `width` | `22` | Panel width in columns (floating; docked width is the layout's `size`) |
| `side` | `right` | `left` or `right` (floating) |
| `show_exited` | `true` | List resurrectable sessions |
| `close_on_jump` | `false` | Docked: close the sidebar after `Enter` jumps to a session or agent (floating always closes) |

## Development

```sh
cargo test                                         # unit tests (host)
cargo build --release --target wasm32-wasip1       # plugin
# from the repo root (the dev layouts load target/wasm32-wasip1/release/zellij-session-sidebar.wasm)
zellij attach --create-background sidebar-dev options --default-layout $PWD/dev/docked.kdl
```

## Releasing

Bump `version` in `Cargo.toml`, commit, then push a matching tag:

```sh
git tag v0.1.0 && git push origin v0.1.0
```

The release workflow tests, builds and attaches `zellij-session-sidebar.wasm` to a GitHub release.

## License

MIT
