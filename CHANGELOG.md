# Changelog

## 0.1.1

- `status`, `deadlines` and filings use the public status page when the TSDR API answers 404, which it
  also does for a key it does not know. Such a key made every filing look missing.

## 0.1.0

- `check`: search federal trademark records for a name, ranked by closeness of name and goods.
- `watch`: report only what is new about a list of names and filings.
- `status` and `deadlines`: where a filing stands and its next dates, each with its rule and source.
