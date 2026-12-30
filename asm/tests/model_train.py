#!/usr/bin/env python3
"""Trains the small model that the turn tests talk to through a real llama.cpp server:

  model_train.py FOLDER       writes FOLDER/model.gguf and FOLDER/template.jinja

It is a real two-layer llama with one token per byte. It has learned the exchanges in LESSONS
and nothing else, so its answers and tool calls are short, complete and the same every time;
the hosted providers need a key and stay untested. The template leaves
out the system prompt and the tools, and in a session of typo everything before the last user
message, which keeps the prompt short enough to train on a CPU.

Needs numpy, jax, optax and gguf; takes a few minutes. Then, with llama-server:

  TYPO_LLAMA_SERVER=.../llama-server TYPO_MODEL=FOLDER make test TESTS=turns
"""
import json
import os
import sys

import gguf
import jax
import jax.numpy as jnp
import numpy as np
import optax

TEMPLATE = """{%- set ns = namespace(last=0) -%}
{%- for m in messages -%}{%- if m.role == 'user' and messages[0].role == 'system' and messages[0].content|length > 500 -%}{%- set ns.last = loop.index0 -%}{%- endif -%}{%- endfor -%}
{%- for t in tools or [] -%}{%- set seen = t | tojson -%}{%- endfor -%}
{%- for m in messages -%}
{%- if m.role == 'system' and m.content|length <= 500 -%}{%- set seen = m.content + '' -%}{%- endif -%}
{%- if loop.index0 >= ns.last and m.role != 'system' -%}
{{- '<|im_start|>' + m.role + '\\n' -}}
{%- if m.role == 'assistant' -%}
{%- if m.reasoning_content -%}{{- '<think>\\n' + m.reasoning_content + '\\n</think>\\n\\n' -}}{%- endif -%}
{%- if m.content -%}{{- m.content -}}{%- endif -%}
{%- for c in m.tool_calls or [] -%}
{%- if (loop.first and m.content) or not loop.first -%}{{- '\\n' -}}{%- endif -%}
{%- set f = c.function if c.function else c -%}
{{- '<tool_call>\\n{"name": "' + f.name + '", "arguments": ' -}}
{%- if f.arguments is string -%}{{- f.arguments -}}{%- else -%}{{- f.arguments | tojson -}}{%- endif -%}
{{- '}\\n</tool_call>' -}}
{%- endfor -%}
{%- elif m.content is string -%}{{- m.content -}}
{%- else -%}{%- for p in m.content -%}{%- if p.type == 'text' -%}{{- p.text -}}{%- endif -%}{%- endfor -%}
{%- endif -%}
{{- '<|im_end|>\\n' -}}
{%- endif -%}
{%- endfor -%}
{%- if add_generation_prompt -%}{{- '<|im_start|>assistant\\n' -}}{%- endif -%}
"""


def call(name, **arguments):
    return f'<tool_call>\n{{"name": "{name}", "arguments": {json.dumps(arguments)}}}\n</tool_call>'


# what the user says -> what the model answers. After a tool result it always says DONE.
DONE = "Done."
LESSONS = {
    "hello": "Hello! I am a small model.",
    "table": "# Title\n\nSome **bold** text and `code`.\n\n- one\n- two\n\n```sh\nls\n```\n",
    "think": "<think>\nThe user wants a thought.\n</think>\n\nI thought about it.",
    "run ls": call("bash", command="ls"),
    "say and run": "Let me look.\n" + call("bash", command="echo looked"),
    "sleep": call("bash", command="sleep 47"),
    "twice": call("bash", command="sleep 1; echo first") + "\n" + call("bash", command="sleep 1; echo second"),
    "write it": call("write", path="made.txt", content="one\ntwo\n"),
    "edit it": call("edit", path="made.txt", edits=[{"oldText": "two", "newText": "three"}]),
    "read it": call("read", path="made.txt"),
    "read missing": call("read", path="missing.txt"),
    "count": "1 and 2 and 3 and 4. " * 14,
}

SPECIAL = ["<|endoftext|>", "<|im_start|>", "<|im_end|>"]
OWN = ["<tool_call>", "</tool_call>", "<think>", "</think>"]
VOCAB = 256 + len(SPECIAL) + len(OWN)
EMBED, HEADS, LAYERS, HIDDEN, LENGTH = 96, 4, 2, 192, 352


def byte_tokens():
    """The names GPT-2 gives to the 256 bytes, in the order used here."""
    order = [*range(33, 127), *range(161, 173), *range(174, 256)]
    names = [chr(b) for b in order]
    for byte in range(256):
        if byte not in order:
            order.append(byte)
            names.append(chr(256 + len(order) - 189))
    return order, names


ORDER, NAMES = byte_tokens()
OF_BYTE = {byte: index for index, byte in enumerate(ORDER)}


def encode(text):
    out = []
    while text:
        for index, name in enumerate(SPECIAL + OWN):
            if text.startswith(name):
                out.append(256 + index)
                text = text[len(name):]
                break
        else:
            out += [OF_BYTE[b] for b in text[0].encode()]
            text = text[1:]
    return out


def example(rng):
    question = list(LESSONS)[rng.integers(len(LESSONS))]
    answer = LESSONS[question]
    prompt = f"<|im_start|>user\n{question}<|im_end|>\n<|im_start|>assistant\n"
    if "<tool_call>" in answer and rng.random() < 0.5:
        results = answer.count("<tool_call>")
        words = ["Exit code 0", "error", "made.txt", "first", "looked", "one", "two", "(no output)", "\n", "Command", "aborted",
                 "Successfully wrote", "8 bytes", "to", "three", "/tmp/x", "missing.txt", "no such file", " ", "[1/3]"]
        prompt += answer + "<|im_end|>\n"
        for _ in range(results):
            count = int(rng.integers(0, 14))
            result = " ".join(words[i] for i in rng.integers(0, len(words), count))
            if rng.random() < 0.3:
                result = "".join(chr(c) for c in rng.integers(32, 127, int(rng.integers(1, 60))))
            prompt += f"<|im_start|>tool\n{result}<|im_end|>\n"
        prompt += "<|im_start|>assistant\n"
        answer = DONE
    before, after = encode(prompt), encode(answer + "<|im_end|>")
    tokens = (before + after)[:LENGTH + 1]
    weights = ([0] * (len(before) - 1) + [1] * len(after))[:LENGTH]
    tokens += [256] * (LENGTH + 1 - len(tokens))
    weights += [0] * (LENGTH - len(weights))
    return tokens, weights


def rotate(x):
    """RoPE on neighbouring pairs, as ggml does for this architecture."""
    size = x.shape[-1]
    angle = jnp.arange(x.shape[1])[:, None] * 10000.0 ** (-jnp.arange(0, size, 2) / size)
    cos, sin = jnp.cos(angle)[None, :, None], jnp.sin(angle)[None, :, None]
    even, odd = x[..., ::2], x[..., 1::2]
    return jnp.stack([even * cos - odd * sin, even * sin + odd * cos], -1).reshape(x.shape)


def norm(x, scale):
    return x * jax.lax.rsqrt(jnp.mean(x * x, -1, keepdims=True) + 1e-5) * scale


def forward(params, tokens):
    x = params["token_embd"][tokens]
    batch, length = tokens.shape
    mask = jnp.tril(jnp.ones((length, length), bool))
    for layer in range(LAYERS):
        p = lambda name: params[f"blk.{layer}.{name}"]
        h = norm(x, p("attn_norm"))
        q, k, v = ((h @ p(name).T).reshape(batch, length, HEADS, -1) for name in ("attn_q", "attn_k", "attn_v"))
        q, k = rotate(q), rotate(k)
        scores = jnp.einsum("bihd,bjhd->bhij", q, k) / (EMBED // HEADS) ** 0.5
        weights = jax.nn.softmax(jnp.where(mask, scores, -1e9), -1)
        x = x + jnp.einsum("bhij,bjhd->bihd", weights, v).reshape(batch, length, EMBED) @ p("attn_output").T
        h = norm(x, p("ffn_norm"))
        x = x + (jax.nn.silu(h @ p("ffn_gate").T) * (h @ p("ffn_up").T)) @ p("ffn_down").T
    return norm(x, params["output_norm"]) @ params["output"].T


def loss_of(params, tokens, weights):
    logits = forward(params, tokens[:, :-1])
    losses = optax.softmax_cross_entropy_with_integer_labels(logits, tokens[:, 1:])
    return (losses * weights).sum() / weights.sum()


def initial(rng):
    make = lambda *shape: jnp.array(rng.standard_normal(shape) * 0.06, jnp.float32)
    params = {"token_embd": make(VOCAB, EMBED), "output": make(VOCAB, EMBED), "output_norm": jnp.ones(EMBED)}
    for layer in range(LAYERS):
        for name in ("attn_q", "attn_k", "attn_v", "attn_output"):
            params[f"blk.{layer}.{name}"] = make(EMBED, EMBED)
        params |= {f"blk.{layer}.attn_norm": jnp.ones(EMBED), f"blk.{layer}.ffn_norm": jnp.ones(EMBED),
                   f"blk.{layer}.ffn_gate": make(HIDDEN, EMBED), f"blk.{layer}.ffn_up": make(HIDDEN, EMBED),
                   f"blk.{layer}.ffn_down": make(EMBED, HIDDEN)}
    return params


def save(params, path):
    writer = gguf.GGUFWriter(path, "llama")
    writer.add_context_length(131072)
    writer.add_embedding_length(EMBED)
    writer.add_block_count(LAYERS)
    writer.add_feed_forward_length(HIDDEN)
    writer.add_head_count(HEADS)
    writer.add_head_count_kv(HEADS)
    writer.add_layer_norm_rms_eps(1e-5)
    writer.add_rope_dimension_count(EMBED // HEADS)
    writer.add_tokenizer_model("gpt2")
    writer.add_tokenizer_pre("default")
    writer.add_token_merges(["h e"])        # one is required; its result is no token, so it never applies
    names = NAMES + SPECIAL + OWN
    writer.add_token_list(names)
    writer.add_token_scores([0.0] * len(names))
    writer.add_token_types([1] * 256 + [3] * len(SPECIAL) + [4] * len(OWN))
    writer.add_bos_token_id(256)
    writer.add_eos_token_id(258)
    writer.add_eot_token_id(258)
    writer.add_add_bos_token(False)
    writer.add_chat_template(TEMPLATE)
    for name, value in params.items():
        writer.add_tensor(name + ".weight", np.asarray(value, np.float32))
    writer.write_header_to_file()
    writer.write_kv_data_to_file()
    writer.write_tensors_to_file()
    writer.close()


def main():
    folder = sys.argv[1]
    os.makedirs(folder, exist_ok=True)
    with open(f"{folder}/template.jinja", "w") as file:
        file.write(TEMPLATE)
    rng = np.random.default_rng(1)
    params = initial(rng)
    steps = int(sys.argv[2]) if len(sys.argv) > 2 else 2500
    optimizer = optax.chain(optax.clip_by_global_norm(1.0),
                            optax.adamw(optax.warmup_cosine_decay_schedule(0, 4e-3, 100, steps, 1e-5)))
    state = optimizer.init(params)

    @jax.jit
    def step(params, state, tokens, weights):
        loss, gradient = jax.value_and_grad(loss_of)(params, tokens, weights)
        updates, state = optimizer.update(gradient, state, params)
        return optax.apply_updates(params, updates), state, loss

    for number in range(steps):
        rows = [example(rng) for _ in range(24)]
        params, state, loss = step(params, state, np.array([r[0] for r in rows]), np.array([r[1] for r in rows], np.float32))
        if number % 100 == 0 or number == steps - 1:
            print(number, float(loss), flush=True)
            save(params, f"{folder}/model.gguf")


main()
