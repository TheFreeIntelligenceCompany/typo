/**
 * The smallest describe/it/expect surface needed by the pinned
 * `plan-mode-utils.test.ts` suite.
 *
 * The suite file is copied byte-for-byte from Pi 1.0.0 except for its single
 * `import { describe, expect, it } from "vitest";` line. This shim lets the
 * original assertion bodies run inside a real extension host, which does not
 * provide a test runner. It deliberately implements only the matchers used by
 * the suite (`toBe`, `toEqual`, `toHaveLength`, `toContain`) and records a
 * failure for any body that throws.
 *
 * `loader.ts` additionally asserts that the shim rejects a known-wrong
 * expectation, so an accidentally-passing no-op cannot manufacture evidence.
 */

export interface ProbeCase {
	title: string;
	fullName: string;
	status: "passed" | "failed";
	error?: string;
}

export interface ProbeControl {
	passed: boolean;
	error?: string;
}

const cases: ProbeCase[] = [];
const stack: string[] = [];

function describe(name: string, body: () => void): void {
	stack.push(name);
	try {
		body();
	} finally {
		stack.pop();
	}
}

function it(name: string, body: () => void): void {
	const row: ProbeCase = {
		title: name,
		fullName: [...stack, name].join(" > "),
		status: "passed",
	};
	cases.push(row);
	try {
		const result = body();
		if (result && typeof (result as any).then === "function") {
			throw new Error("this probe shim only runs synchronous it() bodies");
		}
	} catch (error) {
		row.status = "failed";
		row.error = String((error as any)?.stack ?? error);
	}
}

function fail(message: string): never {
	throw new Error(message);
}

function show(value: unknown): string {
	try {
		return JSON.stringify(value);
	} catch {
		return String(value);
	}
}

function deepEqual(actual: unknown, expected: unknown): boolean {
	if (Object.is(actual, expected)) return true;
	if (typeof actual !== typeof expected) return false;
	if (actual === null || expected === null) return actual === expected;
	if (typeof actual !== "object" || typeof expected !== "object") return false;
	if (Array.isArray(actual) !== Array.isArray(expected)) return false;
	if (Array.isArray(actual) && Array.isArray(expected)) {
		return actual.length === expected.length && actual.every((value, index) => deepEqual(value, expected[index]));
	}
	const actualKeys = Object.keys(actual as object).sort();
	const expectedKeys = Object.keys(expected as object).sort();
	if (!deepEqual(actualKeys, expectedKeys)) return false;
	return actualKeys.every((key) =>
		deepEqual((actual as Record<string, unknown>)[key], (expected as Record<string, unknown>)[key]),
	);
}

function expect(actual: any) {
	return {
		toBe(expected: any): void {
			if (!Object.is(actual, expected)) {
				fail(`expected ${show(actual)} to be ${show(expected)}`);
			}
		},
		toEqual(expected: any): void {
			if (!deepEqual(actual, expected)) {
				fail(`expected ${show(actual)} to equal ${show(expected)}`);
			}
		},
		toHaveLength(expected: number): void {
			if (actual == null || actual.length !== expected) {
				fail(`expected length ${actual?.length} to be ${expected}`);
			}
		},
		toContain(expected: any): void {
			if (actual == null || typeof actual.includes !== "function" || !actual.includes(expected)) {
				fail(`expected ${show(actual)} to contain ${show(expected)}`);
			}
		},
	};
}

export { cases, describe, expect, it };
