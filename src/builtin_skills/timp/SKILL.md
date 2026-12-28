---
name: timp
description: Operate TIMP (TEE Inference Marketplace Protocol) from Typo — explain confidential H200 hardware attestation, inspect Base Sepolia wallet & channel balances (/timp), verify cryptographic Intel TDX + TLS SPKI + EIP-712 receipts (/proof), and reclaim/withdraw testnet USDC.
---

# TIMP (TEE Inference Marketplace Protocol) Skill

Use this skill whenever the user asks how TIMP works, asks whether their session is running inside a confidential GPU enclave, or wants to inspect, fund, verify, or withdraw Base Sepolia testnet USDC.

## How This Session Works
When Typo uses the `timp` provider, your prompts are routed through a verifying TIMP proxy on the user's computer, which Typo starts and stops itself, to a hardware-attested confidential GPU enclave (**Intel TDX + NVIDIA H200 Confidential Computing**):
1. **Hardware & TLS Pinning:** Before sending prompts, the local proxy verifies the enclave's Intel TDX v4 DCAP quote against Intel PCS, checks pinned `MRTD`/`RTMR3` measurements, and pins the enclave's TLS SPKI public key (L4 TLS passthrough — the cloud gateway cannot decrypt prompts or completions).
2. **Model Identity:** The enclave hashes and verifies the loaded model weights and config against a cryptographic model manifest (`Qwen/Qwen4-35B-A3B-FP8`) before serving.
3. **Micropayments & Receipts:** Inference is paid in Base Sepolia testnet USDC via a `DeliveryChannel` smart contract (`0xA54538446Add7a6cCbb62087eA9a433eA712806e`, chain `84532`) using off-chain EIP-712 vouchers and enclave-signed delivery receipts.
4. **Honest Trust Boundary:** Confidential hardware removes trust in the host/cloud operator, not in Intel/NVIDIA silicon or measured open-source enclave code. Metadata (timing, token counts, ciphertext lengths, on-chain channel funding) is outside TEE guarantees.

## Built-in Slash Commands & CLI Tools
- **`/proof`**: Shows the pinned enclave TLS SPKI, active Base Sepolia channel balance, model manifest ID, and latest enclave-signed receipt.
- **`/timp`**: Shows the local Base Sepolia wallet address, ETH/USDC balances, and proxy status.
- **Outside Typo:**
  - `~/.local/bin/timp-demo verify` — cryptographically verify the live H200 TDX quote & TLS pin with 0 tokens spent.
  - `~/.local/bin/timp-demo wallet` / `status` — show wallet address, QR code, and balances.
  - `~/.local/bin/timp-demo reclaim` — close expired (~1h) channels and reclaim unused testnet USDC.
  - `~/.local/bin/timp-demo withdraw <0xDestination> --dry-run` — preview withdrawing free testnet USDC.

## Security Rules (ALWAYS FOLLOW)
1. **NEVER** print, log, or pass `~/.typo/timp/wallet.key` contents to stdout or CLI arguments.
2. **NEVER** pass `Authorization: Bearer ...` tokens on a `curl` command line (`-H`); pass them via stdin (`curl -sS -K -`) so they do not appear in `ps`.
3. **NEVER** disable attestation verification (`--allow-unverified-dev-attestation`) against the live H200 enclave.
