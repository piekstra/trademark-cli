# trademark

Search US trademark records for a name, watch names for new filings, and work out a filing's next
deadlines, from a terminal or a scheduled job.

Unofficial; not affiliated with or endorsed by the United States Patent and Trademark Office
(USPTO). It searches federal records. It is not legal advice, and it never says that a name may be
used.

## Install

```sh
git clone https://github.com/piekstra/trademark-cli && cd trademark-cli && make install
```

`trademark self-update` installs a newer release.

## Check a name

```sh
trademark check "Purple Teapot" --class 21,30 --goods "teapots, tea" \
  --synonym teapot=kettle --part teapot --variant "Purpel Teepot"
```

It asks for the exact phrase, all the words in any order, the name as one word, spelling variants,
sound-alikes and word forms, and your own variants, synonyms and parts. With `--goods` it also asks
for marks that have all but one of the words, for like goods.

- `--class` limits the search to [international classes](https://www.uspto.gov/trademarks/basics/goods-and-services).
  The exact name is looked for in every class.
- `--goods` ranks marks for like goods higher. Use the plain words a record would use: "books, toys".
- `--part` is the word people would remember. It finds the most, and matters most for a short name.
- `--status live|dead|all` picks the records; `live` is the default.
- `--min` is the least closeness shown, `--limit` the most entries per section, and `--pages` how
  many hundred records are read for each question.

Each mark comes with its serial number, owner, goods, status, dates and link. The report ends with
what was searched, what was found and read, and what was not searched. The scores only order the
list: closeness of the name (0 to 100), lowered by up to half where the goods differ.

## Watch names

```sh
trademark watch add "Purple Teapot" --class 21 --goods teapots --part teapot
trademark filings add 90000002 --label "our application"
trademark watch run
```

The first run records what there is. Each later run reports only what is new: a new application, and
a known mark that was published for opposition, registered, or died. For a filing it reports a new
status, new entries in its history, and a deadline 90, 30, 14, 7 and 1 days ahead and once it passed.

| Exit code of `watch run` | Meaning |
|---|---|
| 0 | nothing new |
| 10 | news |
| anything else | it could not run; nothing was recorded, so the next run reports it |

`watch last` shows the last report that had news. `--dry-run` records nothing. `--list FILE` uses
another list than `~/.config/trademark/watch.json`, for example one in a private repository. Each
list has its own state under `~/.local/state/trademark/`.

## Status and deadlines

```sh
trademark status 90000002
trademark deadlines 90000002
trademark deadlines --registration 7000001
trademark deadlines            # every filing on the watch list
```

`deadlines` covers answers to office actions, the statement of use, the opposition period,
maintenance under sections 8, 9, 15 and 71, and reviving an abandoned application. Each date shows
the office's date it is counted from, the rule and the uspto.gov page with the rule. The office's
own notice decides: read it.

## Where the data comes from

| Source | Used for | Access |
|---|---|---|
| The index behind [tmsearch.uspto.gov](https://tmsearch.uspto.gov) | `check`, `watch run` | public, without a documented contract |
| [TSDR](https://tsdr.uspto.gov) public status page | `status`, `deadlines`, filings | public |
| [TSDR API](docs/api.md#the-tsdr-api) | the same, when `TSDR_API_KEY` is set | official, free key |

The office has no official way to search by name; [docs/api.md](docs/api.md) has the details. The
tool sends one request at a time with a pause, keeps answers, names itself honestly, and stops when
the office refuses it or shows a bot check. After a refusal it asks that host nothing for an hour.

A key for the TSDR API is free with a USPTO.gov account, from the
[API Key Manager](https://account.uspto.gov/profile/api-manager). A key from
the Open Data Portal (data.uspto.gov) is another key and does not work here. Give it in the
environment only:

```sh
TSDR_API_KEY="$(security find-generic-password -s uspto-tsdr -a api-key -w)" trademark deadlines
```

## For scripts

`--json` prints one document with a `schema` on every command. Exit codes are the
[family's](https://github.com/piekstra/cli-common/blob/main/DESIGN.md): 0 done, 1 other, 2 usage,
3 the key was refused, 4 not found, 5 the office failed or refused; and 10 for news.

## License

Copyright (C) 2026 piekstra. Licensed under the GNU Affero General Public License,
version 3 only (AGPL-3.0-only); see [LICENSE](LICENSE).
