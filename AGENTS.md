# AGENTS.md: trademark-cli

A Rust CLI (`trademark`) over the USPTO's public trademark records. Read only: no filing, no payment,
no account. It conforms to `piekstra-cli/1` in [cli-common](https://github.com/piekstra/cli-common).

```sh
make verify     # what CI runs: fmt-check, lint, test, smoke. Offline.
make install
```

| Path | What |
|---|---|
| `src/cli.rs`, `src/commands.rs` | the arguments, and what each command does |
| `src/http.rs` | every request: the lock, pause, cache, and stopping on a refusal |
| `src/index.rs` | questions to the search index, and its records |
| `src/names.rs`, `src/goods.rs`, `src/check.rs` | closeness, ranking, the report |
| `src/watch.rs`, `src/store.rs` | what is new, the watch list, the state |
| `src/status.rs`, `src/rules.rs`, `src/dates.rs` | a case's page, and its deadlines |
| `docs/api.md` | the office's ways in, terms and traps |

## Rules

- **Do not work around the office's bot check or limits.** No browser User-Agent, borrowed cookie or
  parallel requests. A refusal is reported and the host is left alone.
- **Never say a name may be used.** The tool reports records. Every report says what was not searched.
- **A failure is never "nothing found".** A partial answer, an unknown form or an unreadable date is
  an error, and a failed `watch run` records nothing.
- **A deadline shows its date, rule and source.** When a rule is unsure, give the earlier date and say
  why. Compare with the office's page before changing one, and update `RULES_READ`.
- **Names, watch lists and reports are private.** They live in local config or a private repository,
  never in code, tests, fixtures, commits or pull requests. Marks in fixtures are invented
  (`tests/fixtures/README.md`).
- **Tests are offline**, against the stand-in server in `tests/cli.rs`. `TRADEMARK_TEST_BASE` takes
  only a loopback address.
- Neutral defaults only. Which names, classes and goods to watch is the caller's choice.
