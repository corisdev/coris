# Contract: the link

## Install

| State | Without asking | Asks first | Refused |
|---|---|---|---|
| `NotInstalled`, `TargetGone` | Linux | macOS: "Install the 'coris' command?" | |
| `OtherCopy` | | both: "'coris' already points to another copy" (Cancel, Replace); on macOS the password dialog follows without the first dialog | |
| `SomethingElse` | | | `<path> is not a Coris command. Move it away and install again.` |
| `Installed`, `ByInstaller` | nothing to do | | |
| Disk image (`/Volumes/…`), translocated (`…/AppTranslocation/…`) | | | `Move Coris to Applications first, then install the command.` |
| Source build | | | `This build of Coris cannot be installed as a command.` |

The state is computed again after the dialog, before the change.

Steps: create the folder if missing; make the link under a temporary name in it;
rename it over the place. On macOS, when that is refused for lack of rights,
once through `/usr/bin/osascript`:

```applescript
on run argv
  do shell script "/bin/mkdir -p /usr/local/bin && { [ ! -e /usr/local/bin/coris ] || [ -L /usr/local/bin/coris ]; } && /bin/ln -sfn " & quoted form of (item 1 of argv) & " /usr/local/bin/coris" with prompt "Coris wants to install the 'coris' command." with administrator privileges
end run
```

`-128`: cancelled, no message. Anything else: an error with the system's text.
The link points at the program inside the bundle or `coris.app`, links resolved.

## Uninstall

Only in the state `Installed`, computed again. Removes that link and nothing
else; the same `osascript` form with `[ -L … ] && /bin/rm /usr/local/bin/coris`
when the folder is not writable.

## After an install

"On `PATH`" is read from `coris_terminal::login_path`, the login shell's own
`PATH`: `login_environment` adds `~/.local/bin` for the agents. If the folder is
missing there (Linux), the notification shows the line for `$SHELL`:

| Shell | Line |
|---|---|
| zsh, bash, others | `export PATH="$HOME/.local/bin:$PATH"` |
| fish | `fish_add_path -U ~/.local/bin` |
