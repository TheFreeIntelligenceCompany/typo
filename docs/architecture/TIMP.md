# TIMP provider

TIMP (TEE Inference Marketplace Protocol) is a hidden provider. Typo talks to a buyer proxy
on this computer; the proxy checks the seller's hardware attestation and pays for the request.

Turn it on with `typo --timp`, or set `TYPO_TIMP=1` to keep it on. It is also on when TIMP is
already set up here: `TIMP_PROXY_URL` or `TIMP_API_KEY` is set, or `~/.typo/timp` holds a wallet
or a proxy token. `--provider timp` and `typo timp` work without the flag.

When it is off, `/login`, the `/` list and `/help` do not mention TIMP, and `/timp`, `/wallet`,
`/proof` and `/keeper` are unknown commands. `/proof` still works for FreePi private models.
`typo --help` and `typo --describe` never list it.

## The network

Typo knows two networks. `TIMP_EXPECTED_CHAIN_ID` (8453 or 84532) chooses one. Without it, the chain that the node of
`TIMP_RPC_URL` reports does. With neither, it is Base Sepolia.

| | Base Sepolia | Base |
|---|---|---|
| Chain ID | 84532 | 8453 |
| Default node | `https://sepolia.base.org` | `https://mainnet.base.org` |
| Payment contract | built in | none: set `TIMP_CONTRACT_ADDRESS` |

`typo timp` and `/timp`, `/proof` and `/keeper` use the USDC and the explorer of that network. `typo timp withdraw`
refuses when the node is on another chain.

`/model` lists the models that the file in `TIMP_MARKET_POLICY` approves, and the first one is the default. Without that
file the default is `Qwen/Qwen4-35B-A3B-FP8`. Choose another with `--model timp/<id>`, or add it under
`providers.timp.models` in `models.json` to see it in `/model`. Typo does not read the model list from the proxy;
`/timp` prints the proxy's list.

## The proxy

Typo starts `timp up` when you choose TIMP. All Typos with the same wallet and settings share it, subagents included.
It stops within a few seconds after the last of them ended, also when they were killed. On Windows it stops with the
Typo that started it, and keeps running if that one is killed. It needs:

- **`timp`**: `timp-protocol` 0.1.0 or later. Typo looks next to `TIMP_PYTHON`, on the `PATH`, and in
  `~/.timp-demo/protocol/.venv`. Version 0.1.0 names the cost of a streamed answer in its last part, newer builds in
  headers. Typo reads both.
- **A wallet** with USDC and a little ETH on that network: `typo timp setup` or `/timp fund`.
- **A provider**: `TIMP_MARKET_ADDRESS` with `TIMP_MARKET_POLICY` and `TIMP_CONTRACT_ADDRESS`, or
  `TIMP_REGISTRY_URL`, `TIMP_REGISTRY_PATH` or `TIMP_PROVIDERS`. All other `TIMP_*` settings of `timp up` work too,
  such as `TIMP_BUDGET_USD`.

If something is missing, the first answer says what, and so does `/timp`.

Each start has a free port and a random token. They are in `~/.typo/timp/timp-proxy.json` and
`timp-proxy.token` (mode 0600). A second
Typo uses the running proxy if both have the same wallet and `TIMP_*` settings, and if its process belongs to the same
user, accepts the token and refuses a wrong one. Otherwise it starts its own.

Each Typo that uses the proxy holds a shared lock on `~/.typo/timp/timp-proxy-<settings>.users`. The system releases it
when the process ends. A small watcher process waits for the exclusive lock and then stops the proxy. A Typo that never
used TIMP holds no lock.

The
wallet database stays where `timp` keeps it, so that Typo and your own `timp` commands know the same deposits.

To run the proxy yourself, set `TIMP_PROXY_URL` and `TIMP_API_KEY`. With only `TIMP_API_KEY`, Typo uses the proxy on
port 8787 if it accepts that token, and starts its own if not.

The agent's tools cannot read or change the wallet key, the wallet database, the reader key or the proxy token, and
cannot run `typo timp withdraw`. That command shows the network, the free amount and the address and asks you to type
`withdraw` in the terminal, once, before it closes deposits or sends anything. If it cannot close the deposits, it sends
the free balance, says that money may still be locked, and ends with an error. It reads no answer from standard input, and refuses to run without a terminal or inside Typo. See "Tool Permissions" in [CONFIGURATION.md](../CONFIGURATION.md) for what the shell
check covers.

## Cost

The footer shows what the newest answer cost, the total of the session, and the wallet: free USDC and unused deposits.
The cost is what the wallet paid, not an estimate from a price list. Messages keep it as `usage.timpCharge`, in
micro-USDC.

The proxy sends the words of an answer before it knows the cost. If the answer breaks off or you cancel it, it may be
paid, and the footer says so: `Total $0.001 + 1 unknown`. Messages keep this as `usage.timpUnknown`: 1 for the first
failure of a request, and -1 for the answer that names its cost after all, so the sum is the number of unknown costs.

## No double payment

Every request has an `Idempotency-Key`. It stays the same until the request is answered, so a retry after a lost
connection, or after the proxy stopped, gets the answer that is already paid. The key is kept in memory: a new Typo
process does not know it. If the proxy answers `x-should-retry: false`, Typo does not repeat the request.

An answer that breaks off after the proxy accepted the request is always repeated with the same key, within the normal
retry limits. After the last attempt the error says that the answer may already be paid. While that is possible, Typo
sends no changed request by itself: no compaction, no other model of a virtual model, and no earlier version of a
freehand transcript. An answer that is complete but ends with an error has a known cost and is not repeated.

Typo waits at least 300 seconds for the next part of an answer, also if `httpIdleTimeoutMs` is shorter (0 still turns
the limit off).

## Variables

| Variable | Purpose |
|---|---|
| `TIMP_PROXY_URL` | Address of a proxy that you run yourself (default: Typo starts one) |
| `TIMP_API_KEY` | Token of your own proxy (default: `~/.typo/timp/proxy.token`) |
| `TIMP_PYTHON` | Python of the environment that has `timp`, for the proxy and the wallet commands |
| `TIMP_RPC_URL` | Address of the node for the proxy and the wallet commands |
| `TIMP_EXPECTED_CHAIN_ID` | 8453 (Base) or 84532 (Base Sepolia) |
| `TIMP_CONTRACT_ADDRESS` | Payment contract. Needed on Base |

The switch is `timp::enabled` in `src/timp.rs`. The proxy is in `src/timp_proxy.rs`.
