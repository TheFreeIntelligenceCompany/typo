FROM node:24-bookworm@sha256:49f7adaf9f1574bc45c20ea317139b39a59d7e758d0e93745e112fd85cb42623 AS grader
RUN apt-get update && apt-get install -y --no-install-recommends python3-venv ripgrep && rm -rf /var/lib/apt/lists/*
RUN python3 -m venv /opt/venv && /opt/venv/bin/pip install MarkupSafe==2.1.5 pytest==8.3.5 pluggy==1.5.0 numpy==1.26.4 hypothesis==6.115.0 attrs==24.2.0 pygments==2.18.0 setuptools==75.6.0
ENV PATH="/opt/venv/bin:${PATH}"
FROM grader AS worker
RUN npm install -g @openai/codex@0.172.0 @anthropic-ai/claude-code@2.1.332
