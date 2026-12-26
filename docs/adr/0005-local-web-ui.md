# 0005: A local web interface instead of a desktop shell

Status: accepted, 2026-12-25

## Context

The interface draws a timeline, source code and memory. It must run on Windows and Linux and must not send a recording anywhere, because recordings can contain secrets.

## Decision

`hindsight serve` listens on `127.0.0.1` and serves an interface that is embedded in the executable.

- The port is chosen by the system unless one is given.
- Start-up prints an address with 128 random bits after the `#`. A browser never sends that part to a server. The page removes it from the address bar and sends it with each request in the `Authorization` header.
- No cookies are used, so another web site cannot make the browser send the secret.
- `Host` and `Origin` are checked, which stops foreign names that point to the loopback address.
- The content security policy allows nothing from outside.
- Answers are JSON over plain HTTP. The browser closes the connection to cancel a question.
- Source files are read only below the folders given with `--source`. Paths in a recording are never opened.

## Alternatives

- A desktop shell: a larger download, a second build per platform, and a dependency on the system's web view.
- A terminal interface: suits stepping, but not a timeline of a billion instructions.

## Consequences

- The static files are readable by every local program. They contain nothing about the recording.
- Everyone who can read the memory or the terminal of the user can read the token. This is the same trust that the recording file itself needs.
