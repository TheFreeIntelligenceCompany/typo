#!/usr/bin/env python3
"""Writes a one-layer llama model with random weights (about 140 kB) for llama-server:
`provider_model.py OUT.gguf [GGUF_PY]`. It talks nonsense, which is enough to compare
how two programs read the same real server. Needs numpy and llama.cpp's gguf package."""
import sys

import numpy as np

if len(sys.argv) > 2:
    sys.path.append(sys.argv[2])
import gguf

tokens, scores, types = [], [], []
def add(t, ty): tokens.append(t); scores.append(0.0 if ty != 1 else -float(len(tokens))); types.append(ty)
bs = list(range(33,127)) + list(range(161,173)) + list(range(174,256))
cs = bs[:]; n = 0
for x in range(256):
    if x not in bs: bs.append(x); cs.append(256+n); n += 1
for c in cs: add(chr(c), 1)
for t in ["<|endoftext|>", "<|im_start|>", "<|im_end|>"]: add(t, 3)
for t in ["<tool_call>", "</tool_call>", "<think>", "</think>", "[TOOL_CALLS]", "[THINK]", "[/THINK]"]: add(t, 4)
n_embd, n_head, n_ff, n_vocab = 32, 4, 64, len(tokens)
w = gguf.GGUFWriter(sys.argv[1], "llama")
w.add_context_length(65536); w.add_embedding_length(n_embd); w.add_block_count(1); w.add_feed_forward_length(n_ff)
w.add_head_count(n_head); w.add_head_count_kv(n_head); w.add_layer_norm_rms_eps(1e-5); w.add_rope_dimension_count(n_embd // n_head)
w.add_tokenizer_model("gpt2"); w.add_tokenizer_pre("default"); w.add_token_merges(["h e"]); w.add_token_list(tokens); w.add_token_scores(scores); w.add_token_types(types)
w.add_bos_token_id(256); w.add_eos_token_id(258); w.add_eot_token_id(258)
w.add_add_bos_token(False)
w.add_chat_template("{% for m in messages %}<|im_start|>{{ m['role'] }}\n{{ m['content'] }}<|im_end|>\n{% endfor %}{% if add_generation_prompt %}<|im_start|>assistant\n{% endif %}")
rng = np.random.default_rng(1)
def t(name, shape, scale=0.1):
    w.add_tensor(name, (rng.standard_normal(shape) * scale).astype(np.float32))
t("token_embd.weight", (n_vocab, n_embd)); t("output_norm.weight", (n_embd,)); out = (rng.standard_normal((n_vocab, n_embd)) * 0.3).astype(np.float32); out[tokens.index("<|endoftext|>"):] *= 0.1; w.add_tensor("output.weight", out)
p = "blk.0."
t(p + "attn_norm.weight", (n_embd,))
for k in ("attn_q", "attn_k", "attn_v", "attn_output"): t(p + k + ".weight", (n_embd, n_embd))
t(p + "ffn_norm.weight", (n_embd,)); t(p + "ffn_gate.weight", (n_ff, n_embd)); t(p + "ffn_down.weight", (n_embd, n_ff)); t(p + "ffn_up.weight", (n_ff, n_embd))
w.write_header_to_file(); w.write_kv_data_to_file(); w.write_tensors_to_file(); w.close()
