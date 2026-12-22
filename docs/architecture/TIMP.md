# TIMP provider

TIMP (TEE Inference Marketplace Protocol) is a hidden provider. Typo talks to a buyer proxy
on this computer; the proxy checks the seller's hardware attestation and pays for the request.

Turn it on with `typo --timp`, or set `TYPO_TIMP=1` to keep it on. It is also on when TIMP is
already set up here: `TIMP_PROXY_URL` or `TIMP_API_KEY` is set, or `~/.typo/timp` holds a wallet
or a proxy token. `--provider timp` and `typo timp` work without the flag.

When it is off, `/login`, the `/` list and `/help` do not mention TIMP, and `/timp`, `/wallet`,
`/proof` and `/keeper` are unknown commands. `/proof` still works for FreePi private models.
`typo --help` and `typo --describe` never list it.

| Variable | Purpose |
|---|---|
| `TIMP_PROXY_URL` | Proxy address (default `http://127.0.0.1:8787/v1`) |
| `TIMP_API_KEY` | Proxy token (default: `~/.typo/timp/proxy.token`, then `timp-local`) |
| `TIMP_RPC_URL` | Base Sepolia RPC address for wallet commands |

The switch is `timp::enabled` in `src/timp.rs`.
