// Public classifier helpers adapted from Pi 1.0.0, copyright 2025 Mario Zechner (MIT).
const nativeClassify = (model, context, options = {}) =>
	globalThis[Symbol.for("pi-port.registry-operation")]("models.classify", model, context, options);

const CHOICE_LABELS = [
    ..."ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789"
];
const SCORE_LABELS = [
    ..."0123456789"
];
const BOOL_LABELS = [
    "Yes",
    "No"
];
export function llamaServerRoot(baseUrl) {
    return baseUrl.replace(/\/+$/u, "").replace(/\/v1$/u, "");
}
function renderState(state) {
    return `State:\n${JSON.stringify(state, null, 1)}`;
}
function questionLabels(question) {
    if (question.type === "choice") {
        const keys = Object.keys(question.criteria);
        if (keys.length < 2 || keys.length > CHOICE_LABELS.length) {
            throw new Error(`A choice question needs 2 to ${CHOICE_LABELS.length} options, got ${keys.length}`);
        }
        return {
            labels: CHOICE_LABELS.slice(0, keys.length),
            keys
        };
    }
    if (question.type === "score") {
        if (question.criteria.length < 2 || question.criteria.length > SCORE_LABELS.length) {
            throw new Error(`A score question needs 2 to ${SCORE_LABELS.length} levels, got ${question.criteria.length}`);
        }
        const labels = SCORE_LABELS.slice(0, question.criteria.length);
        return {
            labels,
            keys: labels
        };
    }
    return {
        labels: BOOL_LABELS,
        keys: [
            "true",
            "false"
        ]
    };
}
function renderTask(question, labels) {
    const head = `Question: ${question.instructions}`;
    if (question.type === "choice") {
        const lines = Object.entries(question.criteria).map(([key, description], index)=>{
            const option = `${key}${description ? `: ${description}` : ""}`;
            return labels ? `${labels[index]}. ${option}` : `- ${option}`;
        });
        return `${head}\n\nOptions:\n${lines.join("\n")}`;
    }
    if (question.type === "score") {
        const lines = question.criteria.map((level, index)=>`${index}. ${level}`);
        return `${head}\n\nLevels:\n${lines.join("\n")}`;
    }
    const meanings = [
        question.criteria.true ? `Yes means: ${question.criteria.true}` : "",
        question.criteria.false ? `No means: ${question.criteria.false}` : ""
    ].filter(Boolean);
    return meanings.length > 0 ? `${head}\n\n${meanings.join("\n")}` : head;
}
function answerInstruction(question) {
    if (question.type === "choice") return "Answer with one letter.";
    if (question.type === "score") return "Answer with one level number.";
    return "Answer Yes or No.";
}
function renderOverview(context) {
    const questions = Object.values(context.questions);
    const intro = questions.length === 1 ? "Task: answer the following question about the state." : "Task: answer each of the following questions about the state.";
    return [
        intro,
        ...questions.map((question)=>renderTask(question, undefined))
    ].join("\n\n");
}
export function renderQuestion(context, id) {
    const question = context.questions[id];
    if (!question) throw new Error(`Unknown question: ${id}`);
    const { labels, keys } = questionLabels(question);
    const state = renderState(context.state);
    const final = `${renderTask(question, labels)}\n\n${answerInstruction(question)}`;
    return {
        content: [
            state,
            renderOverview(context),
            state,
            final
        ].join("\n\n"),
        labels,
        keys
    };
}
export function labelProbabilities(logprobs, temperature) {
    const scaled = logprobs.map((logprob)=>logprob / temperature);
    const max = Math.max(...scaled);
    const weights = scaled.map((value)=>Math.exp(value - max));
    const total = weights.reduce((sum, weight)=>sum + weight, 0);
    return weights.map((weight)=>weight / total);
}
export function peakConfidence(probabilities) {
    const n = probabilities.length;
    const peak = Math.max(...probabilities);
    return Math.min(1, Math.max(0, (n * peak - 1) / (n - 1)));
}
export function answerFromProbabilities(question, keys, probabilities) {
    if (question.type === "bool") {
        return {
            type: "bool",
            probability: probabilities[keys.indexOf("true")]
        };
    }
    const confidence = peakConfidence(probabilities);
    if (question.type === "score") {
        const score = probabilities.reduce((sum, probability, index)=>sum + index * probability, 0);
        return {
            type: "score",
            score,
            confidence
        };
    }
    let best = 0;
    for(let index = 1; index < probabilities.length; index++){
        if (probabilities[index] > probabilities[best]) best = index;
    }
    return {
        type: "choice",
        choice: keys[best],
        probabilities: Object.fromEntries(keys.map((key, index)=>[
                key,
                probabilities[index]
            ])),
        confidence
    };
}

export async function classify(model, context, options = {}) {
	const timestamp = Date.now();
	try {
		if (model.api !== "llama-cpp-classify") {
			throw new Error(`Unsupported classifier API: ${model.api}`);
		}
		const temperature = options.temperature ?? 1;
		if (!Number.isFinite(temperature) || temperature <= 0) {
			throw new Error(`Temperature must be a positive number, got ${temperature}`);
		}
		return await nativeClassify(model, context, options);
	} catch (error) {
		const aborted = options.signal?.aborted === true;
		return {
			api: model.api,
			provider: model.provider,
			model: model.id,
			timestamp,
			stopReason: aborted ? "aborted" : "error",
			answers: {},
			errorMessage: error instanceof Error ? error.message : String(error),
		};
	}
}
