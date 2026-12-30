#!/usr/bin/env python3
"""Downloads the model that the turn tests talk to, and checks it:

  fetch_model.py FILE       writes FILE (397 MB); does nothing when it is already there

It is Qwen3 0.6B (Apache 2.0) in 4 bits, as Docker publishes it in the repository `ai/qwen3`.
The registry names a file by its SHA-256, and nothing but that file is accepted. Then:

  TYPO_LLAMA_SERVER=.../llama-server TYPO_MODEL=FILE make test
"""
import hashlib
import json
import os
import sys
import urllib.request

REPOSITORY = "ai/qwen3"     # tag 0.6b-q4_K_M
SHA256 = "ac2d97712095a558e31573f62f466a3f9d93990898b0ec79d7c974c1780d524a"
SIZE = 396705472


def digest(path):
    with open(path, "rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def problem(path):
    """Why a file is not the model, or None."""
    if not os.path.isfile(path):
        return f"{path} is not a file; tests/fetch_model.py downloads it"
    if os.path.getsize(path) != SIZE or digest(path) != SHA256:
        return f"{path} is not the model that the tests are written for (SHA-256 {SHA256}); tests/fetch_model.py downloads it"
    return None


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    path = sys.argv[1]
    if os.path.exists(path):
        sys.exit(problem(path))
    with urllib.request.urlopen("https://auth.docker.io/token?service=registry.docker.io"
                                f"&scope=repository:{REPOSITORY}:pull", timeout=60) as answer:
        token = json.load(answer)["token"]
    request = urllib.request.Request(f"https://registry-1.docker.io/v2/{REPOSITORY}/blobs/sha256:{SHA256}")
    request.add_unredirected_header("Authorization", f"Bearer {token}")     # not for the host it redirects to
    part, done = f"{path}.part", 0
    with urllib.request.urlopen(request, timeout=60) as answer, open(part, "wb") as file:
        while block := answer.read(1 << 20):
            file.write(block)
            done += len(block)
            if done > SIZE:
                break
    wrong = problem(part)
    if wrong:
        os.remove(part)
        sys.exit(wrong)
    os.rename(part, path)
    print(f"{path}: {SIZE} bytes, SHA-256 {SHA256}")


if __name__ == "__main__":
    main()
