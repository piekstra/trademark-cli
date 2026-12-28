# The office's data: ways in, terms and traps

## Ways in

| Way | What it gives | Access | Used |
|---|---|---|---|
| [TSDR API](#the-tsdr-api), `tsdrapi.uspto.gov` | one case by number | free key from the [API Key Manager](https://account.uspto.gov/profile/api-manager), in the `USPTO-API-KEY` header; 60 requests a minute per key, 4 for PDF and ZIP | with `TSDR_API_KEY` |
| [Open Data Portal](https://data.uspto.gov), `api.uspto.gov` | bulk files, among them each day's applications | its own key, in the `X-API-KEY` header, tied to a USPTO.gov account; 401 without it | no |
| Status page, `tsdr.uspto.gov/statusview/sn<serial>` | one case by number, as HTML | public | without a key |
| Search index, `tmsearch.uspto.gov/prod-stage-v1-0-0/tmsearch` | search by words, classes, goods and dates | public; the office's own search page uses it | `check`, `watch run` |

No official API searches by name. The official alternative is to load the bulk files and search them
locally: tens of gigabytes to start, then a file a day.

## Terms

The [terms of use](https://www.uspto.gov/terms-use-uspto-websites) say the online databases are not
for bulk downloads, and that addresses making "unusually high numbers of database accesses", by hand
or by program, can be blocked. Lookups at a person's pace are not excluded. Hence:

- one request at a time over every process of a user, 1.5 seconds apart, 5 for the status page;
- answers kept for 12 hours (`check`), an hour (`status`, `deadlines`) or 30 minutes (`watch run`);
- only the fields a report shows are asked for, and never attorneys or addresses;
- the User-Agent is `trademark/<version>`;
- HTTP 202, 403, 405 or a challenge header ends the run, and the host is left alone for an hour; 429
  for at least ten minutes. Nothing is worked around: no browser User-Agent, cookie or token.

The search page loads a bot-check script. The index answers without its token. If the office starts to
require one, this way in is closed to the tool and `check` says so.

## The search index

A POST with an Elasticsearch body. Queries use the office's
[field tags](https://www.uspto.gov/trademarks/search/federal-trademark-searching), and answers use other names:

| Tag | Answer | |
|---|---|---|
| `WM` | `wordmark` | also matches translations and other text of the record, so a match need not show the words |
| `LD` | `alive` | `true` or `false` as text |
| `IC` | `internationalClass` | three digits: `009` |
| `GS` | `goodsAndServices` | one entry per class; `(CANCELLED)` or `(ABANDONED)` before a class that no longer counts |
| `FD` | `filedDate` | ranges work; `sort` takes `filedDate` |
| `RN` | `registrationId` | |

- It does not stem: "leap" does not find "leaping". The tool adds prefixes.
- `regexp` matches one word at a time, in lower case.
- `timedOut` or `shardsFailed` means a partial answer. The tool treats it as a failure, since "nothing
  new" from half an index is wrong.
- New applications take days to appear. Every report names the newest filing date in the index.

## The status page

- It answers 503 with "The overall system is currently unavailable" for a serial number it does not
  have, as for an outage.
- It answered 403 to requests closer together than about two seconds.
- `Registration number` addresses (`rn...`) are not used; the index gives the serial number.
- A date that is on the page and does not read is an error, so it cannot turn into "no deadline".

## The TSDR API

- The key comes from <https://account.uspto.gov/profile/api-manager>, signed in with a USPTO.gov account.
  The office's own 401 message names `account.uspto.gov/api-manager/`, which shows a 404 page, and its
  old API catalog, which redirects to the Open Data Portal's front page.
- The Open Data Portal issues its own key, at `data.uspto.gov/apikey`. Neither its menu nor its key
  covers TSDR.
- `content.html` has the same form as the public status page and gives the same data.
- Without a key it answers 401. With a key it does not know it answers 404 with
  `BACKEND RESPONSE STATUS: 404`, the same for an invented key and for one from the Open Data Portal.
  A 404 therefore does not say that a case is missing, and the tool asks the public page.

## Deadline rules

`src/rules.rs` holds the rules, each with its page on uspto.gov, and `RULES_READ` the day they were
last compared with those pages. Actions and filings are recognized by the wording of the case's
history.

## Not verified

- The history wording for a granted extension of time to answer an office action. The report says to
  check it.

Update this page when a host, a limit, a field or a rule changes.
