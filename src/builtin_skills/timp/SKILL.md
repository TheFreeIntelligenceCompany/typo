---
name: timp
description: Operate TIMP (TEE Inference Marketplace Protocol) from Typo — explain confidential H200 hardware attestation, inspect wallet & channel balances (/timp), verify cryptographic Intel TDX + TLS SPKI + EIP-712 receipts (/proof), and reclaim/withdraw USDC.
---

# TIMP (TEE Inference Marketplace Protocol) Skill

Use this skill whenever the user asks how TIMP works, asks whether their session is running inside a confidential GPU enclave, or wants to inspect, fund, verify, or withdraw USDC.

## How This Session Works
When Typo uses the `timp` provider, your prompts are routed through a verifying TIMP proxy on the user's computer, which Typo starts and stops itself, to a hardware-attested confidential GPU enclave (**Intel TDX + NVIDIA H200 Confidential Computing**):
1. **Hardware & TLS Pinning:** Before sending prompts, the local proxy verifies the enclave's Intel TDX v4 DCAP quote against Intel PCS, checks pinned `MRTD`/`RTMR3` measurements, and pins the enclave's TLS SPKI public key (L4 TLS passthrough — the cloud gateway cannot decrypt prompts or completions).
2. **Model Identity:** The enclave hashes and verifies the loaded model weights and config against a cryptographic model manifest (the model that `/model` shows, by default `Jaython/Qwen4-35B-A3B-FP8-Uncensored`) before serving.
3. **Micropayments & Receipts:** Inference is paid in USDC on Base mainnet (`8453`, the default, where it is real money) or Base Sepolia (`84532`) via a `DeliveryChannel` smart contract, as `/timp` shows, using off-chain EIP-712 vouchers and enclave-signed delivery receipts.
4. **Honest Trust Boundary:** Confidential hardware removes trust in the host/cloud operator, not in Intel/NVIDIA silicon or measured open-source enclave code. Metadata (timing, token counts, ciphertext lengths, on-chain channel funding) is outside TEE guarantees.

## Built-in Slash Commands & CLI Tools
- **`/proof`**: Shows the pinned enclave TLS SPKI, active channel balance, model manifest ID, and latest enclave-signed receipt.
- **`/timp`**: Shows the network, the local wallet address, ETH/USDC balances, and proxy status.
- **`/timp setup`**, **`/timp fund`**: Install the verifier and show the address to fund.
- **`/timp reclaim`**: Close expired deposits (spends a little ETH on gas).
- **`/timp withdraw <0xDestination>`**: Preview; with `--confirm` it sends the USDC. Only the user can run it.
- **In a terminal:**
  - `typo timp status`: wallet, balances, contract and proxy.
  - `typo timp withdraw <0xDestination> --dry-run`: preview a withdrawal.
  - `typo timp withdraw <0xDestination>`: reclaim expired channels and send the USDC. Only the user can run it.

## Security Rules (ALWAYS FOLLOW)
1. **NEVER** print, log, or pass `~/.typo/timp/wallet.key` contents to stdout or CLI arguments.
2. **NEVER** pass `Authorization: Bearer ...` tokens on a `curl` command line (`-H`); pass them via stdin (`curl -sS -K -`) so they do not appear in `ps`.
3. **NEVER** disable attestation verification (`--allow-unverified-dev-attestation`) against the live H200 enclave.
