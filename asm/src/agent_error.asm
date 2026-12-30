; A failed reply in plain words: plain_error of interactive/transcript.rs and the names of
; provider_names.rs in ../src.
%include "src/agent.inc"

section .rodata
; the names people know providers by, for ids that differ from them
names:
    db "openai-codex", 0, "OpenAI Codex", 0
    db "claude-code", 0, "Claude Code", 0
    db "amazon-bedrock", 0, "Amazon Bedrock", 0
    db "ant-ling", 0, "Ant Ling", 0
    db "anthropic", 0, "Anthropic", 0
    db "azure-openai-responses", 0, "Azure OpenAI", 0
    db "baseten", 0, "Baseten", 0
    db "boundless", 0, "Boundless", 0
    db "cerebras", 0, "Cerebras", 0
    db "cloudflare-ai-gateway", 0, "Cloudflare AI Gateway", 0
    db "cloudflare-workers-ai", 0, "Cloudflare Workers AI", 0
    db "deepseek", 0, "DeepSeek", 0
    db "fireworks", 0, "Fireworks", 0
    db "free-pi", 0, "FreePi", 0
    db "free-pi-defense", 0, "FreePi Defense", 0
    db "google", 0, "Google", 0
    db "google-vertex", 0, "Google Vertex AI", 0
    db "github-copilot", 0, "GitHub Copilot", 0
    db "radius", 0, "Radius", 0
    db "typesafe", 0, "TypeSafe", 0
    db "groq", 0, "Groq", 0
    db "huggingface", 0, "Hugging Face", 0
    db "kimi-coding", 0, "Kimi For Coding", 0
    db "meta", 0, "Meta", 0
    db "minimax", 0, "MiniMax", 0
    db "minimax-cn", 0, "MiniMax CN", 0
    db "mistral", 0, "Mistral", 0
    db "moonshotai", 0, "Moonshot AI", 0
    db "moonshotai-cn", 0, "Moonshot AI CN", 0
    db "nvidia", 0, "NVIDIA", 0
    db "openai", 0, "OpenAI", 0
    db "opencode", 0, "OpenCode Zen", 0
    db "opencode-go", 0, "OpenCode Go", 0
    db "openrouter", 0, "OpenRouter", 0
    db "qwen-token-plan", 0, "Qwen Token Plan", 0
    db "qwen-token-plan-cn", 0, "Qwen Token Plan CN", 0
    db "qwen-token-plan-individual", 0, "Qwen Token Plan Individual", 0
    db "together", 0, "Together", 0
    db "timp", 0, "TIMP (TEE Inference)", 0
    db "vercel-ai-gateway", 0, "Vercel AI Gateway", 0
    db "xai", 0, "xAI", 0
    db "xiaomi", 0, "Xiaomi", 0
    db "xiaomi-token-plan-ams", 0, "Xiaomi Token Plan AMS", 0
    db "xiaomi-token-plan-cn", 0, "Xiaomi Token Plan CN", 0
    db "xiaomi-token-plan-sgp", 0, "Xiaomi Token Plan SGP", 0
    db "zai", 0, "Z.AI", 0
    db "zai-coding-cn", 0, "Z.AI Coding CN", 0
    db "302ai", 0, "302.AI", 0
    db "abacus", 0, "Abacus RouteLLM", 0
    db "ai21", 0, "AI21", 0
    db "aihubmix", 0, "AIHubMix", 0
    db "aimlapi", 0, "AI/ML API", 0
    db "alibaba", 0, "Alibaba Cloud (Qwen)", 0
    db "alibaba-cn", 0, "Alibaba Cloud CN (Qwen)", 0
    db "alibaba-coding-plan", 0, "Alibaba Coding Plan", 0
    db "amazon-nova", 0, "Amazon Nova", 0
    db "arcee", 0, "Arcee AI", 0
    db "berget", 0, "Berget AI", 0
    db "byteplus", 0, "BytePlus ModelArk", 0
    db "cheaperinference", 0, "Cheaper Inference", 0
    db "chutes", 0, "Chutes", 0
    db "cohere", 0, "Cohere", 0
    db "cortecs", 0, "Cortecs", 0
    db "crusoe", 0, "Crusoe Cloud", 0
    db "deepinfra", 0, "DeepInfra", 0
    db "digitalocean", 0, "DigitalOcean", 0
    db "edenai", 0, "Eden AI", 0
    db "featherless", 0, "Featherless", 0
    db "friendli", 0, "FriendliAI", 0
    db "gmicloud", 0, "GMI Cloud", 0
    db "greenpt", 0, "GreenPT", 0
    db "helicone", 0, "Helicone", 0
    db "hetzner", 0, "Hetzner", 0
    db "hpc-ai", 0, "HPC-AI", 0
    db "hyperbolic", 0, "Hyperbolic", 0
    db "inception", 0, "Inception", 0
    db "inference-net", 0, "Inference.net", 0
    db "io-net", 0, "io.net", 0
    db "jan", 0, "Jan", 0
    db "kilo", 0, "Kilo Gateway", 0
    db "llama-cpp", 0, "llama.cpp server", 0
    db "llmgateway", 0, "LLM Gateway", 0
    db "lmstudio", 0, "LM Studio", 0
    db "longcat", 0, "LongCat", 0
    db "lyber", 0, "Lyber (abliterated)", 0
    db "modelscope", 0, "ModelScope", 0
    db "morph", 0, "Morph", 0
    db "nano-gpt", 0, "NanoGPT", 0
    db "nearai", 0, "NEAR AI", 0
    db "nebius", 0, "Nebius Token Factory", 0
    db "novita", 0, "Novita AI", 0
    db "nscale", 0, "Nscale", 0
    db "ollama", 0, "Ollama", 0
    db "ollama-cloud", 0, "Ollama Cloud", 0
    db "opper", 0, "Opper", 0
    db "ovhcloud", 0, "OVHcloud", 0
    db "parasail", 0, "Parasail", 0
    db "perplexity", 0, "Perplexity", 0
    db "phala", 0, "Phala", 0
    db "poe", 0, "Poe", 0
    db "poolside", 0, "Poolside", 0
    db "prime-intellect", 0, "Prime Intellect", 0
    db "qiniu", 0, "Qiniu", 0
    db "regolo", 0, "Regolo AI", 0
    db "reka", 0, "Reka", 0
    db "requesty", 0, "Requesty", 0
    db "sakana", 0, "Sakana AI", 0
    db "sambanova", 0, "SambaNova", 0
    db "sarvam", 0, "Sarvam AI", 0
    db "scaleway", 0, "Scaleway", 0
    db "siliconflow", 0, "SiliconFlow", 0
    db "siliconflow-cn", 0, "SiliconFlow CN", 0
    db "stackit", 0, "STACKIT", 0
    db "stepfun", 0, "StepFun", 0
    db "stepfun-cn", 0, "StepFun CN", 0
    db "surplusintelligence", 0, "Surplus Intelligence", 0
    db "synthetic", 0, "Synthetic", 0
    db "tencent", 0, "Tencent TokenHub", 0
    db "tinfoil", 0, "Tinfoil", 0
    db "upstage", 0, "Upstage", 0
    db "venice", 0, "Venice AI", 0
    db "vllm", 0, "vLLM", 0
    db "volcengine", 0, "Volcengine Ark", 0
    db "vultr", 0, "Vultr", 0
    db "wandb", 0, "Weights & Biases", 0
    db "writer", 0, "Writer", 0
    db "zenmux", 0, "ZenMux", 0
    db "zhipuai", 0, "Zhipu AI (GLM)", 0
    db 0

; what tells a connection failure, in lower case
transport:
    db "curl: (", 0, "could not resolve host", 0, "could not resolve proxy", 0, "connection refused", 0
    db "failed to connect", 0, "couldn't connect", 0, "timed out", 0, 0
key_words:
    db "api key", 0, "api_key", 0, "unauthorized", 0, "authentication", 0, 0
locals:
    db "localhost", 0, "127.", 0, "0.0.0.0", 0, "[::1]", 0, 0

section .bss
alignb 8
e_lower:    resb BUF_size           ; the error in lower case

section .text

; display_name: in rdi, rsi = provider id       out rax, rdx = its name, or the id
PRIV display_name
    ENTER
    mov r12, rdi
    mov r13, rsi
    lea rbx, [names]
.next:
    cmp byte [rbx], 0
    je .own
    mov rdi, rbx
    call str_len
    mov rdx, r12
    mov rcx, r13
    mov rdi, rbx
    mov rsi, rax
    lea rbx, [rbx + rax + 1]        ; the name
    call str_eq
    mov r14d, eax
    mov rdi, rbx
    call str_len
    test r14d, r14d
    jnz .found
    lea rbx, [rbx + rax + 1]
    jmp .next
.found:
    mov rdx, rax
    mov rax, rbx
    LEAVE
.own:
    mov rax, r12
    mov rdx, r13
    LEAVE

; ag_shown_name: the name models.json gives a provider, else the one people know it by.
; in  rdi, rsi = provider id        out rax, rdx (without control characters)
FUNC ag_shown_name
    ENTER
    mov r12, rdi
    mov r13, rsi
    call cfg_provider_name
    test rax, rax
    jz .known
    mov rsi, rax
    lea rdi, [a_run]
    call arena_dup
    mov r14, rax
    ; char::is_control: C0, DEL and C1
    xor ecx, ecx
    xor esi, esi
.byte:
    cmp rcx, rdx
    jae .cleaned
    movzx eax, byte [r14 + rcx]
    inc rcx
    cmp al, 32
    jb .byte
    cmp al, 127
    je .byte
    cmp al, 0xc2
    jne .put
    cmp rcx, rdx
    jae .put
    cmp byte [r14 + rcx], 0xa0
    jae .put
    inc rcx
    jmp .byte
.put:
    mov [r14 + rsi], al
    inc rsi
    jmp .byte
.cleaned:
    mov rax, r14
    mov rdx, rsi
    test rsi, rsi
    jnz .out
.known:
    mov rdi, r12
    mov rsi, r13
    call display_name
.out:
    LEAVE

; any_of: does the lowered error hold (esi = 0), or a text start with (esi = 1), one of a list?
; in  rdi = list, esi, rdx, rcx = text      out eax
PRIV any_of
    ENTER
    mov rbx, rdi
    mov r12d, esi
    mov r13, rdx
    mov r14, rcx
.next:
    xor eax, eax
    cmp byte [rbx], 0
    je .out
    mov rdi, rbx
    call str_len
    mov rdi, r13
    mov rsi, r14
    mov rdx, rbx
    mov rcx, rax
    lea rbx, [rbx + rax + 1]
    test r12d, r12d
    jnz .start
    call str_find
    test rax, rax
    js .next
    mov eax, 1
.out:
    LEAVE
.start:
    call str_starts
    test eax, eax
    jz .next
    LEAVE

%macro LOWER_HAS 2                  ; jump when the lowered error holds a text
    mov rdi, [e_lower + BUF.ptr]
    mov rsi, [e_lower + BUF.len]
    LSTR rdx, rcx, %1
    call str_find
    test rax, rax
    jns %2
%endmacro

; ag_plain_error: say what happened and what to do.
; in  rdi = BUF* to append to, rsi = the failed reply
; out eax = 1; 0 when there is no better sentence than the error itself
FUNC ag_plain_error
    ENTER 80
    %define .raw    L(0)
    %define .url    L(16)
    %define .name   L(32)
    %define .id     L(48)
    mov rbx, rdi
    mov r12, rsi
    JSTR r12, "errorMessage"
    mov [.raw], rax
    mov [.raw + 8], rdx
    test rdx, rdx
    jz .none
    mov qword [e_lower + BUF.len], 0
    lea rdi, [e_lower]
    mov rsi, rax
    call str_lower
    JSTR r12, "provider"
    test rax, rax
    jz .none
    mov [.id], rax
    mov [.id + 8], rdx
    LOWER_HAS "support tool use", .no_tools
    LOWER_HAS "does not support tools", .no_tools
    mov rdi, [.id]
    mov rsi, [.id + 8]
    LSTR rdx, rcx, "free-pi"
    call str_starts
    test eax, eax
    jnz .none
    mov rdi, [.id]
    mov rsi, [.id + 8]
    call ag_shown_name
    mov [.name], rax
    mov [.name + 8], rdx
    ; the HTTP status it starts with
    mov r13, [.raw]
    cmp qword [.raw + 8], 4
    jb .no_status
    cmp byte [r13 + 3], ':'
    je .digits
    cmp byte [r13 + 3], ' '
    jne .no_status
.digits:
    mov rdi, r13
    mov esi, 3
    call str_to_u64
    test edx, edx
    jz .no_status
    mov r14, [.name]
    mov r15, [.name + 8]
    cmp eax, 401
    je .key
    cmp eax, 403
    je .forbidden
    cmp eax, 402
    je .credit
    cmp eax, 429
    je .limit
    cmp eax, 404
    je .missing
    cmp eax, 400
    jne .none
    LOWER_HAS "not a valid model", .no_model
    LOWER_HAS "model_not_found", .no_model
    jmp .none
.missing:
    LOWER_HAS "model", .no_model
    LOWER_HAS "no body", .no_model
    jmp .none
.no_model:
    BFMT rbx, "This model is not available from %s. Choose another with /model.", r14, r15
    jmp .hint
.forbidden:
    lea rdi, [key_words]
    xor esi, esi
    mov rdx, [e_lower + BUF.ptr]
    mov rcx, [e_lower + BUF.len]
    call any_of
    test eax, eax
    jz .none
.key:
    BFMT rbx, "%s refused your key. Change it in /provider.", r14, r15
    jmp .hint
.credit:
    BFMT rbx, "%s needs credit on your account. Add some there, or choose another model with /model.", r14, r15
    jmp .hint
.limit:
    BFMT rbx, "%s is limiting your requests. Wait a minute, or choose another model with /model.", r14, r15
    jmp .hint
.no_tools:
    JSTR r12, "model"
    test rax, rax
    jnz .named
    LSTR rax, rdx, "This model"
.named:
    BFMT rbx, "%s cannot use tools, which Typo needs. Choose another model with /model.", rax, rdx
    jmp .said
.no_status:
    mov r14, [.name]
    mov r15, [.name + 8]
    LOWER_HAS "stream ended without", .stopped
    ; a credential command that fails or hangs is not the network
    LOWER_HAS "credential command", .none
    lea rdi, [transport]
    xor esi, esi
    mov rdx, [e_lower + BUF.ptr]
    mov rcx, [e_lower + BUF.len]
    call any_of
    test eax, eax
    jz .none
    ; the address, which is only known for the model in use, without a path and a password
    JSTR [ag_model], "provider"
    mov rdi, rax
    mov rsi, rdx
    mov rdx, [.id]
    mov rcx, [.id + 8]
    call str_eq
    test eax, eax
    jz .no_host
    JSTR [ag_model], "baseUrl"
    test rax, rax
    jz .no_host
    mov [.url], rax
    mov [.url + 8], rdx
    mov rdi, rax
    mov rsi, rdx
    LSTR rdx, rcx, "://"
    call str_find
    test rax, rax
    js .rest
    add rax, 3
    add [.url], rax
    sub [.url + 8], rax
.rest:
    mov r12, [.url]                 ; start of the host
    mov r13, r12                    ; its end
    mov rcx, [.url + 8]
    add rcx, r12
.host:
    cmp r13, rcx
    jae .have_host
    mov al, [r13]
    cmp al, '/'
    je .have_host
    cmp al, '?'
    je .have_host
    cmp al, '#'
    je .have_host
    inc r13
    cmp al, '@'
    cmove r12, r13
    jmp .host
.have_host:
    sub r13, r12
    jz .no_host
    lea rdi, [locals]
    mov esi, 1
    mov rdx, r12
    mov rcx, r13
    call any_of
    test eax, eax
    LSTR rax, rdx, "Start it"
    jnz .unreachable
    LSTR rax, rdx, "Check your connection"
.unreachable:
    BFMT rbx, "Could not reach %s (%s). %s, or change its address in /provider.", r14, r15, r12, r13, rax, rdx
    jmp .hint
.no_host:
    BFMT rbx, "Could not reach %s. Check its address in /provider.", r14, r15
    jmp .said
.stopped:
    BFMT rbx, "%s stopped before finishing its reply. Try again, or choose another model with /model.", r14, r15
.hint:                              ; why the key was refused, when Typo knows
    mov r12, [.raw]
    mov r13, [.raw + 8]
.line:
    mov rdi, r12
    mov rsi, r13
    mov dl, 10
    call str_find_byte
    test rax, rax
    cmovs rax, r13
    mov r14, rax
    mov rdi, r12
    mov rsi, r14
    LSTR rdx, rcx, " looks like a variable name"
    call str_find
    test rax, rax
    jns .tell
    inc r14
    add r12, r14
    sub r13, r14
    ja .line
    jmp .said
.tell:
    BFMT rbx, " %s", r12, r14
.said:
    mov eax, 1
    LEAVE
.none:
    xor eax, eax
    LEAVE
