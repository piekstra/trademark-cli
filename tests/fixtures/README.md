# Fixtures

Answers of the office's search index and status page, in their real structure with invented content.
The structure was read from public answers on 2026-12-28.

- Every mark, owner and date is invented. Serial numbers start with `9000000` and registration
  numbers with `700000`; they stand for nothing.
- No real record goes in here, even a public one: records name people and their addresses.
- `@TODAY@` in `search-newest.json` is replaced by the test server.

| File | Answer |
|---|---|
| `search.json` | the index, for the spelling question |
| `search-none.json` | the index, for any other question |
| `search-later.json` | the same with one new application |
| `search-newest.json` | the newest filing date in the index |
| `status-action.html` | a pending application with an office action |
| `status-registered.html` | a registration |
| `status-unknown.html` | what a serial number the office does not have gets, with HTTP 503 |
