// Provider names and login prompts from Pi's built-in provider definitions.
pub(crate) const PROVIDERS: &[(&str, &str, &str)] = &[
    (
        "amazon-bedrock",
        "Amazon Bedrock",
        "Amazon Bedrock bearer token",
    ),
    ("ant-ling", "Ant Ling", "Ant Ling API key"),
    ("anthropic", "Anthropic", "Anthropic API key"),
    (
        "azure-openai-responses",
        "Azure OpenAI",
        "Azure OpenAI API key",
    ),
    ("baseten", "Baseten", "Baseten API key"),
    ("boundless", "Boundless", "Boundless API key"),
    ("cerebras", "Cerebras", "Cerebras API key"),
    (
        "cloudflare-ai-gateway",
        "Cloudflare AI Gateway",
        "Cloudflare API key",
    ),
    (
        "cloudflare-workers-ai",
        "Cloudflare Workers AI",
        "Cloudflare API key",
    ),
    ("deepseek", "DeepSeek", "DeepSeek API key"),
    ("fireworks", "Fireworks", "Fireworks API key"),
    ("free-pi", "FreePi", "FreePi token"),
    ("free-pi-defense", "FreePi Defense", "FreePi token"),
    ("google", "Google", "Gemini API key"),
    ("google-vertex", "Google Vertex AI", "Google Cloud API key"),
    ("github-copilot", "GitHub Copilot", "GitHub Copilot token"),
    ("radius", "Radius", "Radius API key"),
    ("typesafe", "TypeSafe", "TypeSafe API key"),
    ("groq", "Groq", "Groq API key"),
    ("huggingface", "Hugging Face", "Hugging Face token"),
    ("kimi-coding", "Kimi For Coding", "Kimi API key"),
    ("meta", "Meta", "Meta Model API key"),
    ("minimax", "MiniMax", "MiniMax API key"),
    ("minimax-cn", "MiniMax CN", "MiniMax CN API key"),
    ("mistral", "Mistral", "Mistral API key"),
    ("moonshotai", "Moonshot AI", "Moonshot AI API key"),
    ("moonshotai-cn", "Moonshot AI CN", "Moonshot AI API key"),
    ("nvidia", "NVIDIA", "NVIDIA API key"),
    ("openai", "OpenAI", "OpenAI API key"),
    ("opencode", "OpenCode Zen", "OpenCode API key"),
    ("opencode-go", "OpenCode Go", "OpenCode API key"),
    ("openrouter", "OpenRouter", "OpenRouter API key"),
    (
        "qwen-token-plan",
        "Qwen Token Plan",
        "Qwen Token Plan API key",
    ),
    (
        "qwen-token-plan-cn",
        "Qwen Token Plan CN",
        "Qwen Token Plan CN API key",
    ),
    (
        "qwen-token-plan-individual",
        "Qwen Token Plan Individual",
        "Qwen Token Plan Individual API key",
    ),
    ("together", "Together", "Together API key"),
    ("timp", "TIMP (TEE Inference)", "TIMP API key (optional)"),
    (
        "vercel-ai-gateway",
        "Vercel AI Gateway",
        "Vercel AI Gateway API key",
    ),
    ("xai", "xAI", "xAI API key"),
    ("xiaomi", "Xiaomi", "Xiaomi API key"),
    (
        "xiaomi-token-plan-ams",
        "Xiaomi Token Plan AMS",
        "Xiaomi Token Plan AMS API key",
    ),
    (
        "xiaomi-token-plan-cn",
        "Xiaomi Token Plan CN",
        "Xiaomi Token Plan CN API key",
    ),
    (
        "xiaomi-token-plan-sgp",
        "Xiaomi Token Plan SGP",
        "Xiaomi Token Plan SGP API key",
    ),
    ("zai", "Z.AI", "Z.AI API key"),
    ("zai-coding-cn", "Z.AI Coding CN", "Z.AI Coding CN API key"),
];

pub(crate) fn display_name(id: &str) -> &str {
    if id == "openai-codex" {
        return "OpenAI Codex";
    }
    PROVIDERS
        .iter()
        .find_map(|&(key, name, _)| (key == id).then_some(name))
        .unwrap_or(match id {
            "ollama" => "Ollama",
            "lmstudio" => "LM Studio",
            _ => id,
        })
}
