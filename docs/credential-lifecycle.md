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
python3 tests/reference/credential-interop.py \
  /tmp/pi-v100-darwin-reference/pi/pi target/debug/pi-port
```

The first script exits 0 only when every parsed result matches. It reports
separate results for legacy migrations, credential resolution and loopback token refresh.
The second drives both binaries through one shared profile, covering serial and
deterministic concurrent rotation, malformed stores, stale locks, cancellation,
and cleanup. Rust regressions are in `tests/credential_lifecycle.rs`,
`tests/auth_command.rs`, and `src/resources/auth_storage_tests.rs`.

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
- Concurrent refreshes serialize. Pi locks `auth.json.lock` (a
  `proper-lockfile` directory) before reading, keeps it across the provider
  request, writes in place with mode `0600`, and removes the directory on
  release. Rust now does the same: a directory lock at the literal
  `<agent>/auth.json.lock` path, a 30-second stale threshold, and removal on
  drop. Asynchronous credential reads wait up to 30 seconds and honor the
  caller's cancellation signal; synchronous writes use Pi's ten 20 ms retries
  (200 ms) before failing. On Unix the guard refreshes the lock directory mtime
  every 10 seconds (Pi refreshes every 15) so a long refresh is not treated as
  stale; Windows builds do not run that heartbeat and are unverified. Older
  pi-port builds used a regular advisory `flock` file at that path; Rust waits
  for and then reclaims such a file, and current builds leave no lock behind.
  The refresh path and the `auth check`/`print-*` credential listing read
  under this lock. Two processes refreshing the same profile produce one
  gateway request, and the second reader observes the rotated token.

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
with mode `0600`. `oauth.json.migrated` is kept beside it. The refresh lock is
the same `auth.json.lock` directory Pi uses, held across the provider request;
the per-provider `oauth-refresh-<hash>.lock` files from earlier pi-port builds
are no longer created and are ignored if present.

## Known gaps

| Gap | Effect | Status |
| --- | --- | --- |
| Port does not write `models-store.json` during legacy credential migration | Pi may create/update this adjacent model-preference store; credential content itself matches | Cosmetic/adjacent; not changed |
| Migrated settings and credentials | Rust adds a trailing LF after nonempty JSON. The pinned Pi executable wrote neither file with a trailing LF. | Parsed migration contents match |
| Profiles written by pi-port before this change contain a regular `auth.json.lock` file | Pi 1.0.0 waits for its 15-second credential deadline and fails `Failed to resolve credential`; current Rust reclaims the file for an older process, removes it, and rotates | Tested in `credential-interop.py`; run Rust once to migrate |
| Concurrent read during Pi's in-place write | Refresh and credential-listing reads now take the directory lock, so those paths cannot observe a partial Pi write | Tested by gated filesystem and simultaneous races |
| Other direct `auth.json` readers (footer, catalog, llama state) | These parse without the directory lock; a read concurrent with Pi's in-place write can fail and is retried or displayed as missing until the next read | Not exercised as a live race; refresh and `auth check` are locked |
| Lock behavior on native Windows and network filesystems | `create_dir`, directory mtime staleness, and rename semantics differ from the POSIX host used here | Not exercised; unverified |
| Symlinked `auth.json` | The lock is taken at the literal path (matching Pi), but Rust still writes through the canonical target | Not exercised; unverified |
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

`tests/reference/credential-interop.py` additionally compares both binaries
against one shared profile. Its gateway issues a unique `access-N`/`refresh-N`
pair per request so a lost update or duplicate rotation is visible. It covers:

- serial `pi -> rust` and `rust -> pi`;
- deterministic concurrent orderings, where the first process is held in the
  gateway before the second starts, plus simultaneous races and native
  Pi/Pi and Rust/Rust races;
- invalid JSON, array, `null`, string, empty, and missing `auth.json`, in both
  orders, checking exit status, stderr, document preservation, and no refresh;
- stale lock directories reclaimed by each binary and in both serial orders;
- the legacy regular lock file: Pi cannot reclaim it, Rust migrates it, and Pi
  then succeeds on the same profile;
- SIGINT while a waiter is blocked behind the other implementation's refresh,
  checking prompt exit, no waiter write, one request, and the holder's rotation;
- absence of `auth.json.lock`, `oauth-refresh-*.lock`, and temporary files after
  every scenario.

The gateway is a local `ThreadingHTTPServer` bound to `127.0.0.1`; every
profile is a temporary `HOME` plus `PI_CODING_AGENT_DIR`, and the only provider
is a synthetic `fixture`. No live provider endpoint is contacted.

### Observed pre-fix failures

Running the same interop script against the binary built from `7a55983` (before
the directory lock) produced 48 failures. The representative failures were:

- `serial:rust-pi`: the second run failed `Error: Failed to resolve credential`
  after the Rust run left `auth.json.lock` and
  `oauth-refresh-f16d...lock` behind.
- `concurrent:pi-first`: the Rust waiter exited immediately instead of waiting;
  a second gateway request was made; Pi's rotation was lost.
- `concurrent:rust-first`: Pi failed with `Failed to resolve credential`
  because Rust held only the per-provider advisory file.
- `race:*`: one or both processes failed and lock artifacts remained in most
  repetitions.
- `stale-lock:pi-port`: Rust could not open the lock directory as a file, so it
  never reclaimed Pi's stale directory.
- `legacy-lock`: Pi failed on the regular lock file, Rust succeeded but left the
  file, and Pi still failed afterwards.
- `cancel:pi-holder-rust-waiter`: the Rust waiter already exited with status 1
  before SIGINT, and a second refresh request was observed.
- `native:rust-rust`: the single-refresh result was correct but
  `auth.json.lock` and `oauth-refresh-...lock` remained.

The fixed binary passes the complete script on macOS arm64. Native Windows,
network filesystems, symlinked stores, login/logout during a held refresh, and
real provider refresh endpoints remain unverified here.
