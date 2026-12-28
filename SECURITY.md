# Security

Report a vulnerability privately, through this repository's "Security" tab.

- The tool sends the names you search to the USPTO and to nobody else. There is no telemetry. A name
  not yet filed is visible to the office's servers when you search it.
- It holds no credential. `TSDR_API_KEY`, if set, is read from the environment, sent only to
  `tsdrapi.uspto.gov` in a header, and never printed or stored.
- Your watch list (`~/.config/trademark/`), its state (`~/.local/state/trademark/`) and kept answers
  (`~/.cache/trademark/`) are readable by you only.
- Only the latest release receives fixes.
