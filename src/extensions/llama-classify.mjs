// Public @earendil-works/pi-ai/api/llama-cpp-classify compatibility.
// The pure helpers below follow Pi 1.0.0's public implementation; transport,
// prompt rendering, retries, token caching, and probability decoding stay in
// the native models.classify operation through the established SDK bridge.

const nativeClassify = (model, context, options = {}) =>
	globalThis[Symbol.for("pi-port.registry-operation")]("models.classify", model, context, options);

export function llamaServerRoot(baseUrl) {
	return new URL(baseUrl).pathname.replace(/\/+$/, "").endsWith("/v1")
		? baseUrl.replace(/\/v1\/?$/, "")
		: baseUrl;
}

export function renderQuestion(id, question) {
	if (question.type === "bool") {
		const values = question.criteria;
		return `<question id="${id}">\n${question.instructions}\nAnswer Yes or No.\n</question>\nRespond with exactly Yes or No.`;
	}
	if (question.type === "choice") {
		const options = Object.keys(question.criteria);
		return options.length === 2
			? `<question id="${id}">\n${question.instructions}\nAnswer with one option number.\n1. ${options[0]}\n2. ${options[1]}\n</question>\nRespond with exactly one option number.`
			: `<question id="${id}">\n${question.instructions}\nAnswer with one option number.\n${options.map((option, index) => `${index + 1}. ${option}`).join("\n")}\n</question>\nRespond with exactly one option number.`;
	}
	const criteria = question.criteria;
	return `<question id="${id}">\n${question.instructions}\nAnswer with one level number.\n${criteria.map((level, index) => `${index + 1}. ${level}`).join("\n")}\n</question>\nRespond with exactly one level number.`;
}

export function labelProbabilities(logprobs, labels, temperature = 1) {
	const probabilities = {};
	let total = 0;
	for (const label of labels) {
		const logprob = logprobs.get(label);
		const probability = Math.exp((logprob ?? -1e4) / temperature);
		probabilities[label] = probability;
		total += probability;
	}
	if (total <= 0) return probabilities;
	for (const label of labels) probabilities[label] /= total;
	return probabilities;
}

export function answerFromProbabilities(question, probabilities) {
	if (question.type === "bool") {
		const yes = probabilities.Yes ?? 0;
		const no = probabilities.No ?? 0;
		return { type: "bool", probability: yes };
	}
	if (question.type === "score") {
		const levels = question.criteria.map((_, index) => String(index + 1));
		let expectation = 0;
		let maximumProbability = 0;
		for (const level of levels) {
			const probability = probabilities[level] ?? 0;
			expectation += probability * Number(level);
			maximumProbability = Math.max(maximumProbability, probability);
		}
		return {
			type: "score",
			score: expectation / question.criteria.length,
			confidence: maximumProbability,
		};
	}
	const options = Object.keys(question.criteria);
	let choice = options[0];
	let confidence = 0;
	options.forEach((option, index) => {
		const probability = probabilities[String(index + 1)] ?? 0;
		if (probability > confidence) {
			confidence = probability;
			choice = option;
		}
	});
	return { type: "choice", choice, probabilities, confidence };
}

export function peakConfidence(probabilities) {
	return Math.max(0, ...Object.values(probabilities));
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
