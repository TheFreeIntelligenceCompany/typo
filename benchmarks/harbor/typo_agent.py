"""Run Typo as a Harbor agent: --agent typo_agent:Typo

Typo takes Pi's flags, settings folder and JSON events, so Harbor's Pi agent does everything
except the installation. The `pi` command in the task's container is Typo.
"""

import shlex
from typing import override

from harbor.agents.installed.node_install import nvm_node_install_snippet
from harbor.agents.installed.pi import Pi, PiOptions
from harbor.environments.base import BaseEnvironment
from pydantic import Field


class TypoOptions(PiOptions):
    append_system_prompt: str | None = Field(
        default=None,
        description=(
            "Text appended to the system prompt, to try out prompt wording against a "
            "released build before baking it into one."
        ),
    )


class Typo(Pi):
    options_model = TypoOptions
    options: TypoOptions

    @staticmethod
    @override
    def name() -> str:
        return "typo"

    @override
    def build_cli_flags(self) -> str:
        flags = super().build_cli_flags()
        if not self.options.append_system_prompt:
            return flags
        extra = f"--append-system-prompt {shlex.quote(self.options.append_system_prompt)}"
        return f"{flags} {extra}" if flags else extra

    @override
    def _reads_prompt_from_stdin(self) -> bool:
        return True  # Harbor decides this by Pi's version numbers.

    @override
    async def install(self, environment: BaseEnvironment) -> None:
        if self.mcp_servers or self.options.max_turns is not None:
            raise ValueError("MCP servers and max_turns use Pi-only add-ons in Harbor")
        await self.ensure_system_dependencies(environment, ("curl",))
        package = shlex.quote(f"free-typo-code@{self._version or 'latest'}")
        await self.exec_as_agent(
            environment,
            command=(
                "set -euo pipefail; "
                f"{nvm_node_install_snippet()} && npm install -g {package} && "
                'ln -sf "$(command -v typo)" "$(dirname "$(command -v typo)")/pi" && '
                # The npm package only warns when its download failed.
                "pi --version"
            ),
        )
