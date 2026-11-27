# Credential and OAuth lifecycle parity

This assignment compared credential migration, precedence, refresh, expiry,
deletion/logout, and file fallback against official Pi 1.0.0. The comparison used
synthetic `auth.json`, `oauth.json`, and `models.json` files, an isolated
`PI_CODING_AGENT_DIR`, and loopback OAuth gateways. No real credential was read,
printed, or sent to a provider.

Reference executable: `/tmp/pi-v100-darwin-reference/pi/pi` (`--version` 1.0.0).
Rust candidate: `target/debug/pi-port` at the revision containing this document.

Run the differential check:

```sh
python3 tests/reference/credential-lifecycle.py \
  /tmp/pi-v100-darwin-reference/pi/pi target/debug/pi-port
```

The script exits 0 only when every parsed result matches. It reports
separate results for legacy migrations, credential resolution and loopback token refresh.
Rust regressions are in `tests/credential_lifecycle.rs` and
`tests/auth_command.rs`.

## Precedence

Credentials are resolved in this order for an explicitly named provider:

1. **Stored `auth.json` record.** A record owns the provider before ambient
   credentials. Records are classified with JavaScript truthiness:
   - A `null`, `false`, `0`, or empty-string record is absent.
   - A truthy non-object, or an object without a recognized `type`, is
     unusable and suppresses every fallback.
   - `type: "oauth"` uses the stored access token. Falsy access values are
     treated as no token; truthy values are stringified as JavaScript does
     (`5` → `5`, `true` → `true`, `[]` → ``, `{}` → `[object Object]`).
   - `type: "api_key"` resolves `key` as a literal, `$ENV`, `${ENV}`, or
     `!command`. The record's own `env` map is consulted for these templates,
     with JavaScript string coercion for truthy non-string values (`5` → `5`,
     `true` → `true`, `[]` → ``, `{}` → `[object Object]`). An empty or
     unresolved key falls through to ambient credentials, never to
     `models.json` `apiKey`.
2. **`models.json` `apiKey`.** Used only when there is no stored record and no
   runtime key.
3. **Ambient credentials.** The provider's environment variables from the
   process environment only. A stored record's `env` map resolves that record's
   own key template; Pi does not use it for the ambient fallback.
4. **None.**

Custom providers with no ambient environment mapping keep the
`Missing stored API key` error instead of inventing an environment name.

A `null` record is pathological but handled like Pi's split code paths:
`auth check` treats it as absent and may fall back to ambient credentials,
`auth print-*` reports `Failed to resolve credential` (Pi's credential listing
throws), and model enumeration reports invalid state.

## Migration

Legacy `oauth.json` and `auth.json` `apiKeys` are consolidated into `auth.json`.
The resulting object spreads credential fields as JavaScript does, so string,
array, primitive, and `null` legacy shapes produce the same stored JSON. Numeric
keys are written first in ascending index order, then the remaining keys in
insertion order. `oauth.json` is renamed to `oauth.json.migrated` only after a
successful write.

The reference script compares the parsed `auth.json`, the migrated marker, and
`settings.json` for all tested shapes.

## Refresh and expiry

- Default refresh trigger: `expires <= now + max(5 minutes, --min-expiry)`.
- `--min-expiry` accepts `ms`, `s`, `m`, and `h`, case-insensitively. Values
  that overflow a JavaScript `Number` become `Infinity`; the Rust parser maps
  them to `u64::MAX`, which gives the same always-due and post-refresh
  too-soon outcomes.
- Stored `expires` is coerced with JavaScript `Number()` semantics. Missing
  values and `NaN` are not due. `null`, `false`, and `""` become 0 and are due.
  Strings accept whitespace, decimal/exponent forms, `0x`/`0b`/`0o`,
  `Infinity`, and `-Infinity`; spellings such as `inf` and `-inf` are `NaN`, as
  in JavaScript. Arrays are stringified first; objects are `NaN`.
- `--no-refresh` never performs a network request and returns command references
  verbatim instead of executing them.
- A successful refresh persists the rotated record before any minimum-validity
  decision. If the caller required a minimum validity and the new token is
  still too close to expiry, the command fails with
  `OAuth refresh returned a token that expires too soon for <provider>`, while
  the rotated token remains stored. Pi does the same.
- Pi performs no post-refresh field validation. A missing `access`, missing
  `refresh`, or non-numeric `expires_in` is persisted as Pi persists it. The
  Rust credential reader mirrors that laxness instead of inventing a schema
  error.
- Refresh requests stringify the stored refresh field as URLSearchParams does. Missing, null, boolean, numeric, array and object fields are checked against the wire request and the resulting CLI output.
- Radius refresh copies `access_token`, `refresh_token`, and `scope` only when
  the response contains them, computes `expires` as
  `Date.now() + Number(expires_in) * 1000 - 60_000`, and rejects only a
  malformed or literal-`null` JSON body.
- Concurrent refreshes serialize. Two processes refreshing the same profile
  produce one gateway request, and the second reader observes the rotated token.
  The reference script checks the request count and both outputs.

## Deletion and logout

Interactive `/logout` reads the current auth object, lists only records with
`type` `api_key` or `oauth`, removes the selected provider, and refreshes model
state. A missing or unusable record is not listed; empty storage prints the
same "No stored credentials to remove" message as Pi. Unrelated records survive
the write. The existing PTY regression
`tests/terminal.rs::provider_login_rotates_credentials_and_logout_removes_them_live`
covers login, rotation, logout, file mode, and credential discovery by a later
process.

The reference script does not drive interactive login/logout: the representative
PTY fixture does not exit after `/quit` on this host even with the base revision
`37e9f66`, so the terminal suite is not a usable gate here. A no-quit variant of
`tests/fixtures/provider_auth.py` completed all credential assertions with the
Rust binary; the same hang was reproduced with the base binary. This is recorded
as an environment/harness limitation, not a credential regression.

## Keychain and file fallback

Pi has no keychain, keyring, libsecret, or OS credential-manager integration.
A search of the pinned TypeScript tree and the official binary's package set
found none. The implemented fallback is therefore file plus environment/command
resolution, not keychain plus file.

`auth.json` is written atomically through a private temporary file and rename
with mode `0600`. `oauth.json.migrated` is kept beside it. Refresh locks are
per-provider files in the agent directory.

## Known gaps

| Gap | Effect | Status |
| --- | --- | --- |
| Port does not write `models-store.json` during legacy credential migration | Pi may create/update this adjacent model-preference store; credential content itself matches | Cosmetic/adjacent; not changed |
| Migrated settings and credentials | Rust adds a trailing LF after nonempty JSON. The pinned Pi executable wrote neither file with a trailing LF. | Parsed migration contents match |
| Refresh lock file `oauth-refresh-<hash>.lock` remains on disk | Pi's `proper-lockfile` removes its `.lock` directory on release | Harmless empty lock file; concurrency behavior matches |
| Interactive login/logout PTY comparison | Official Pi's prompt never appeared in the ad-hoc harness used here; Rust flow passes | Source review plus existing Rust PTY regression only |
| Logout during an in-flight refresh | Not directly compared | Reference script covers concurrent refresh, not the deletion race |

## Reference coverage

`tests/reference/credential-lifecycle.py` compares:

- migration of string, array, `null`, number, boolean, empty-object,
  empty-string, and missing legacy stores;
- environment-only, stored-vs-environment, record `env` maps (including
  non-string values and the ambient fallback ignoring those values), unresolved
  keys with and without ambient fallback, command references with and without
  `--no-refresh`, OAuth-vs-environment, unusable records, `null` records, and
  missing/empty auth files;
- `--min-expiry` parsing and overflow;
- loopback Radius refresh modes: success, short-lived success, HTTP 400/500,
  malformed JSON, missing access/refresh/expiry, and string expiry;
- stored expiry coercion values, including arrays, objects, hex/binary/octal,
  exponents, infinities, `NaN`, and `-inf`;
- JavaScript `String(number)` thresholds for stored `env` values and OAuth
  access values, including `1e21`, `1e-7`, and rounded 20-digit numbers, in
  both printed credentials and `check --json` output;
- `--no-refresh` request suppression and concurrent refresh serialization.

The gateway is a local `ThreadingHTTPServer`; no live provider endpoint is
contacted.
